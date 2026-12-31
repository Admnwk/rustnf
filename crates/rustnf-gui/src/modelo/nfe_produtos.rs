// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O cadastro de produtos como a tela o ve: o que a loja vende, com o NCM, a origem e o detalhe fiscal que a pessoa
//! fixou, para a proxima nota nao pedir tudo de novo. O cadastro gravado e' o COMUM da aplicacao
//! (`<pasta>/cadastros/produtos.json`, o mesmo da linha de comando, da API e do `rustnf mcp`): aqui so' se traduz um no
//! outro ([`Produto::do_cadastro`], [`Produto::para_cadastro`]). O arquivo antigo da janela (`<pasta>/produtos.json`,
//! [`Cadastro::ler`]) so' e' lido para passar os produtos dele ao cadastro comum, uma vez. Sem janela.

use rustnf_app::cadastros::{
    IbsCbsDoProduto, IcmsDoProduto, PisCofinsDoProduto, Produto as ProdutoDoCadastro,
    SeletivoDoProduto,
};
use rustnf_app::notas::sem_acento;
use serde::{Deserialize, Serialize};

use super::mascara::{
    decimal_para_dinheiro, dinheiro_para_decimal, formatar_dinheiro, quantidade_com_milhar,
};
use super::nfe_campos::CampoItem;
use super::nfe_fiscal::{opcoes_de_icms, Icms, Origem};
use super::nfe_ibscbs::leva_o_grupo;
use super::nfe_nova::{ContextoNfe, ItemNfe};
use super::nfe_seletivo::{dia_do_cadastro, so_o_que_vale, sujeito, SeletivoDoItem};

/// O nome do arquivo ANTIGO da janela, na pasta de notas (so' se le para passar ao cadastro comum).
pub const ARQUIVO: &str = "produtos.json";

/// O nome que o arquivo antigo ganha depois de passar ao cadastro comum (fica guardado, nunca e' apagado).
pub const ARQUIVO_MIGRADO: &str = "produtos.json.migrado";

/// A versao do formato do arquivo.
pub const VERSAO: u32 = 1;

/// Teto de leitura do arquivo: 8 MiB (uns 20 mil produtos).
pub const LIMITE: u64 = 8 * 1024 * 1024;

/// Quantos produtos o cadastro guarda.
pub const MAXIMO: usize = 20_000;

/// O detalhe fiscal que a pessoa fixou no produto: vale em toda nota e nunca e' trocado pela tabela.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Fixado {
    /// Como o ICMS se comporta.
    pub icms: Option<Icms>,
    /// A aliquota do ICMS, em percentual.
    pub aliquota_icms: String,
    /// CFOP escolhido a mao.
    pub cfop: Option<String>,
    /// CST ou CSOSN escolhido a mao.
    pub icms_codigo: Option<String>,
    /// CST do PIS e da COFINS escolhido a mao.
    pub pis_cst: Option<String>,
}

impl Fixado {
    /// Nada foi fixado.
    #[must_use]
    pub fn vazio(&self) -> bool {
        *self == Self::default()
    }
}

/// Um produto do cadastro.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Produto {
    /// O codigo na loja (a chave do produto no cadastro).
    pub codigo: String,
    /// O que e'.
    pub descricao: String,
    /// A unidade.
    pub unidade: String,
    /// O valor de uma unidade, como a tela mostra (`15,90`).
    pub valor: String,
    /// O NCM.
    pub ncm: String,
    /// O CEST, se tem.
    pub cest: String,
    /// A origem da mercadoria (0 a 8).
    pub origem_mercadoria: u8,
    /// Fabrico ou revendo.
    pub origem: Origem,
    /// O detalhe fiscal fixado.
    pub fixado: Fixado,
    /// Excecao da TIPI.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub extipi: String,
    /// O Imposto Seletivo, sem o que e' de cada venda.
    #[serde(skip_serializing_if = "SeletivoDoItem::vazio")]
    pub seletivo: SeletivoDoItem,
    /// A classificacao do IBS/CBS (`cClassTrib`); vazia = 000001, tributacao integral.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub class_trib: String,
}

impl Default for Produto {
    fn default() -> Self {
        Self {
            codigo: String::new(),
            descricao: String::new(),
            unidade: "UN".into(),
            valor: String::new(),
            ncm: String::new(),
            cest: String::new(),
            origem_mercadoria: 0,
            origem: Origem::default(),
            fixado: Fixado::default(),
            extipi: String::new(),
            seletivo: SeletivoDoItem::default(),
            class_trib: String::new(),
        }
    }
}

impl Produto {
    /// O produto serve para ser guardado: tem descricao e NCM de 8 digitos.
    #[must_use]
    pub fn completo(&self) -> bool {
        !self.descricao.trim().is_empty()
            && self.ncm.chars().filter(char::is_ascii_digit).count() == 8
    }

    /// O item da nota que o produto vira: quantidade 1, e o detalhe fixado.
    #[must_use]
    pub fn para_item(&self) -> ItemNfe {
        ItemNfe {
            codigo: self.codigo.clone(),
            descricao: self.descricao.clone(),
            unidade: self.unidade.clone(),
            valor: self.valor.clone(),
            ncm: self.ncm.clone(),
            cest: self.cest.clone(),
            origem_mercadoria: self.origem_mercadoria,
            origem: self.origem,
            icms: self.fixado.icms,
            aliquota_icms: self.fixado.aliquota_icms.clone(),
            cfop: self.fixado.cfop.clone(),
            icms_codigo: self.fixado.icms_codigo.clone(),
            pis_cst: self.fixado.pis_cst.clone(),
            extipi: self.extipi.clone(),
            seletivo: self.seletivo.clone(),
            class_trib: self.class_trib.clone(),
            do_cadastro: true,
            ..ItemNfe::default()
        }
    }

    /// O produto que o item da nota diz.
    #[must_use]
    pub fn do_item(i: &ItemNfe) -> Self {
        let fixado = Fixado {
            icms: i.icms,
            aliquota_icms: i.aliquota_icms.clone(),
            cfop: i.cfop.clone(),
            icms_codigo: i.icms_codigo.clone(),
            pis_cst: i.pis_cst.clone(),
        };
        Self {
            codigo: i.codigo.trim().to_string(),
            descricao: i.descricao.trim().to_string(),
            unidade: i.unidade.trim().to_uppercase(),
            valor: i.valor.trim().to_string(),
            ncm: i.ncm.chars().filter(char::is_ascii_digit).collect(),
            cest: i.cest.chars().filter(char::is_ascii_digit).collect(),
            origem_mercadoria: i.origem_mercadoria,
            origem: i.origem,
            fixado,
            extipi: i.extipi.trim().to_string(),
            seletivo: i.seletivo.do_cadastro(),
            class_trib: i.class_trib.trim().to_string(),
        }
    }
}

#[derive(Serialize)]
struct Gravacao<'a> {
    versao: u32,
    produtos: &'a [Produto],
}

#[derive(Deserialize)]
struct Leitura {
    versao: u32,
    #[serde(default)]
    produtos: Vec<Produto>,
}

/// O cadastro.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Cadastro {
    /// Os produtos, na ordem em que entraram.
    pub produtos: Vec<Produto>,
}

/// A cClassTrib da tributacao integral: a que vale para o produto sem classificacao.
const INTEGRAL: &str = "000001";

/// Como o cadastro foi lido.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Lido {
    /// O cadastro (vazio se o arquivo nao serviu).
    pub cadastro: Cadastro,
    /// O que dizer a pessoa quando o arquivo existia e nao serviu.
    pub aviso: Option<String>,
    /// O arquivo foi lido (ou ainda nao existe). `false`: o cadastro vazio nao diz nada, e o que a tela ja' tem fica.
    pub lida: bool,
}

/// O aviso do arquivo que nao serviu.
pub const AVISO_ARQUIVO_RUIM: &str = "O arquivo de produtos está ilegível ou é de outra versao do programa: a lista abriu vazia e o arquivo não foi mexido. Ele só é trocado quando você guardar um produto.";

/// O que [`Cadastro::guardar`] fez.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Guardado {
    /// Acrescentou o produto.
    Novo,
    /// Trocou o produto do mesmo codigo (ou da mesma descricao, sem codigo).
    Trocado,
    /// O cadastro esta cheio: nada mudou.
    Cheio,
}

impl Cadastro {
    /// Le os bytes do arquivo. Arquivo ilegivel, de outra versao ou grande demais: lista vazia e um aviso.
    #[must_use]
    pub fn ler(bytes: &[u8]) -> Lido {
        Self::ler_com(bytes, MAXIMO)
    }

    /// Como [`Cadastro::ler`], com TODOS os produtos do arquivo: a migracao para o cadastro comum leva a lista inteira
    /// (antes ela passava so' os primeiros [`MAXIMO`] e o resto ficava no arquivo antigo guardado).
    #[must_use]
    pub fn ler_tudo(bytes: &[u8]) -> Lido {
        Self::ler_com(bytes, usize::MAX)
    }

    fn ler_com(bytes: &[u8], maximo: usize) -> Lido {
        let ruim = || Lido {
            cadastro: Self::default(),
            aviso: Some(AVISO_ARQUIVO_RUIM.into()),
            lida: false,
        };
        if bytes.len() as u64 > LIMITE {
            return ruim();
        }
        match serde_json::from_slice::<Leitura>(bytes) {
            Ok(l) if l.versao == VERSAO => {
                let mut produtos = l.produtos;
                // acima do maximo a lista abre com os primeiros e diz que cortou (antes cortava calada)
                let aviso = (produtos.len() > maximo).then(|| {
                    format!(
                        "O arquivo de produtos tem {} produtos; a lista mostra os primeiros {maximo}.",
                        produtos.len()
                    )
                });
                produtos.truncate(maximo);
                Lido {
                    cadastro: Self { produtos },
                    aviso,
                    lida: true,
                }
            }
            _ => ruim(),
        }
    }

    /// Os bytes do arquivo.
    #[must_use]
    pub fn codificar(&self) -> Vec<u8> {
        let mut texto = serde_json::to_string_pretty(&Gravacao {
            versao: VERSAO,
            produtos: &self.produtos,
        })
        .unwrap_or_default();
        texto.push('\n');
        texto.into_bytes()
    }

    /// As posicoes dos produtos que casam com o texto (descricao sem acento, codigo ou NCM), no maximo `limite`. Texto
    /// vazio: os primeiros.
    #[must_use]
    pub fn indices(&self, texto: &str, limite: usize) -> Vec<usize> {
        let palavras: Vec<String> = sem_acento(texto)
            .split_whitespace()
            .map(str::to_string)
            .collect();
        self.produtos
            .iter()
            .enumerate()
            .filter(|(_, p)| {
                let alvo = format!(
                    "{} {} {}",
                    sem_acento(&p.descricao),
                    sem_acento(&p.codigo),
                    p.ncm
                );
                palavras.iter().all(|w| alvo.contains(w.as_str()))
            })
            .map(|(i, _)| i)
            .take(limite)
            .collect()
    }

    /// Os produtos que casam com o texto, no maximo `limite`.
    #[must_use]
    pub fn buscar(&self, texto: &str, limite: usize) -> Vec<&Produto> {
        self.indices(texto, limite)
            .into_iter()
            .filter_map(|i| self.produtos.get(i))
            .collect()
    }

    /// Guarda o produto: troca o que tem o mesmo codigo (ou, sem codigo, a mesma descricao) e acrescenta o que e' novo.
    /// Diz o que fez: acrescentou, trocou o do mesmo codigo (ou da mesma descricao, sem codigo) ou recusou porque o
    /// cadastro esta cheio (antes `false` servia aos dois ultimos).
    pub fn guardar(&mut self, produto: Produto) -> Guardado {
        let mesmo = |p: &Produto| {
            if produto.codigo.is_empty() {
                p.codigo.is_empty() && sem_acento(&p.descricao) == sem_acento(&produto.descricao)
            } else {
                p.codigo == produto.codigo
            }
        };
        if let Some(existente) = self.produtos.iter_mut().find(|p| mesmo(p)) {
            *existente = produto;
            return Guardado::Trocado;
        }
        if self.produtos.len() >= MAXIMO {
            return Guardado::Cheio;
        }
        self.produtos.push(produto);
        Guardado::Novo
    }

    /// Apaga o produto da posicao `i`.
    pub fn apagar(&mut self, i: usize) -> Option<Produto> {
        (i < self.produtos.len()).then(|| self.produtos.remove(i))
    }

    /// Tem o produto de codigo `codigo`.
    #[must_use]
    pub fn tem(&self, codigo: &str) -> bool {
        !codigo.is_empty() && self.produtos.iter().any(|p| p.codigo == codigo)
    }

    /// O produto do cadastro que ja' usa o codigo DIGITADO na nota para outra coisa (outro NCM ou outro nome): guardar trocaria um
    /// pelo outro. O escolhido do cadastro nao passa por aqui.
    #[must_use]
    pub fn dono_do_codigo(&self, i: &ItemNfe) -> Option<&Produto> {
        let p = Produto::do_item(i);
        if i.do_cadastro {
            return None;
        }
        // a mesma comparacao de quem grava: sem diferenca de maiusculas e de acentos, e o sem codigo se acha pela descricao
        let codigo = sem_acento(&codigo_para_o_cadastro(&p.codigo, &p.descricao));
        let nome = |t: &str| sem_acento(t.trim());
        self.produtos.iter().find(|q| {
            let outro_nome = nome(&q.descricao) != nome(&p.descricao);
            !codigo.is_empty()
                && sem_acento(q.codigo.trim()) == codigo
                && if p.codigo.is_empty() {
                    // com outro nome, quem grava da' outro codigo
                    q.ncm != p.ncm && !outro_nome
                } else {
                    q.ncm != p.ncm || outro_nome
                }
        })
    }

    /// Os produtos desta nota que entram no cadastro ao autorizar: os que a pessoa deixou marcados e que ainda nao
    /// estao nele (o que ja esta, so' se atualiza se a pessoa o editou na nota) e que estao completos.
    #[must_use]
    pub fn novos_da_nota(&self, itens: &[ItemNfe]) -> Vec<Produto> {
        itens
            .iter()
            .filter(|i| i.guardar && self.dono_do_codigo(i).is_none())
            .map(|i| self.com_o_que_ja_respondeu(i))
            .filter(Produto::completo)
            .filter(|p| !self.tem(&p.codigo) || !self.iguais(p))
            .collect()
    }

    /// O produto da nota; digitado (e nao escolhido do cadastro) e sem a resposta do Imposto Seletivo ou a classificacao do
    /// IBS/CBS, fica com as que o cadastro ja' tem para o mesmo codigo e o mesmo NCM.
    fn com_o_que_ja_respondeu(&self, i: &ItemNfe) -> Produto {
        let mut p = Produto::do_item(i);
        // a nota nunca troca a classificacao que o cadastro tem: quem a troca ou tira e' a tela Produtos. Com outro NCM e' outro
        // produto, e a do antigo nao passa a ele, como o Imposto Seletivo
        if let Some(c) = self.class_trib_de(i) {
            p.class_trib = c;
        }
        if i.do_cadastro {
            return p;
        }
        if let Some(q) = self.o_mesmo(&p) {
            if p.seletivo.classe.trim().is_empty() {
                p.seletivo.clone_from(&q.seletivo);
                if p.extipi.is_empty() {
                    p.extipi.clone_from(&q.extipi);
                }
            }
        }
        p
    }

    /// O produto do cadastro com o mesmo codigo e o mesmo NCM.
    fn o_mesmo(&self, p: &Produto) -> Option<&Produto> {
        let codigo = sem_acento(&p.codigo);
        (self.produtos.iter())
            .find(|q| !codigo.is_empty() && sem_acento(q.codigo.trim()) == codigo && q.ncm == p.ncm)
    }

    /// Fica com o cadastro lido de novo. A leitura que falhou nao joga fora a lista que a tela tem. O `aviso` da tela so' sai do
    /// lugar para outro, ou quando era de uma leitura que falhou (`ruim`): o da passagem do arquivo antigo vem uma vez so'.
    pub fn receber(&mut self, lido: Lido, aviso: &mut Option<String>, ruim: &mut bool) {
        if lido.aviso.is_some() || *ruim {
            *aviso = lido.aviso;
        }
        *ruim = !lido.lida;
        if lido.lida {
            *self = lido.cadastro;
        }
    }

    /// Poe nos produtos da nota a classificacao do IBS/CBS que falta ([`Self::class_trib_que_falta`]), se a empresa
    /// leva o grupo. Devolve a posicao dos que mudaram.
    pub fn completar(&self, itens: &mut [ItemNfe], c: &ContextoNfe) -> Vec<usize> {
        if !leva_o_grupo(c) {
            return Vec::new();
        }
        let mut mudaram = Vec::new();
        for (n, i) in itens.iter_mut().enumerate() {
            if let Some(class) = self.class_trib_que_falta(i) {
                i.class_trib = class;
                mudaram.push(n);
            }
        }
        mudaram
    }

    /// Poe nos itens do cupom a classificacao do IBS/CBS de hoje no cadastro: no Caixa ela nao se digita, e a de antes da mudanca
    /// em Produtos nao vale mais. Diz se algum mudou.
    pub fn seguir(&self, itens: &mut [ItemNfe], c: &ContextoNfe) -> bool {
        let mut mudou = false;
        for i in itens.iter_mut().filter(|_| leva_o_grupo(c)) {
            if let Some(q) = self.o_mesmo(&Produto::do_item(i)) {
                if q.class_trib != i.class_trib {
                    i.class_trib.clone_from(&q.class_trib);
                    mudou = true;
                }
            }
        }
        mudou
    }

    /// Poe o texto no campo do produto da nota e devolve como ele fica, e se a classificacao do IBS/CBS saiu. Trocado o codigo ou o
    /// NCM, sai a que veio com o produto (mesmo que o cadastro ja' tenha outra): era do que ele era antes. A que a pessoa digitou
    /// fica.
    pub fn definir_na_nota(
        &self,
        i: &mut ItemNfe,
        campo: CampoItem,
        texto: &str,
    ) -> (String, bool) {
        let qual = |i: &ItemNfe| {
            let p = Produto::do_item(i);
            (sem_acento(&p.codigo), p.ncm)
        };
        let (antes, do_cadastro) = (qual(i), self.class_trib_de(i));
        let class_antes = i.class_trib.clone();
        let normal = campo.definir(i, texto);
        // com outro codigo ja' nao e' o produto escolhido: guardar trocaria o que usa esse codigo
        if campo == CampoItem::Codigo && qual(i).0 != antes.0 {
            i.do_cadastro = false;
        }
        // o campo da tela tambem avisa quando o programa o preenche: so' o texto novo e' da pessoa
        if i.class_trib != class_antes {
            i.class_trib_digitada = !i.class_trib.is_empty();
            i.class_trib_que_saiu.clear();
        }
        let class = i.class_trib.trim();
        let veio_com_ele = !i.class_trib_digitada || do_cadastro.as_deref() == Some(class);
        let sai = matches!(campo, CampoItem::Codigo | CampoItem::Ncm)
            && !class.is_empty()
            && veio_com_ele
            && qual(i) != antes
            && self.class_trib_de(i).as_deref() != Some(class);
        if sai {
            i.class_trib_que_saiu = std::mem::take(&mut i.class_trib);
            i.class_trib_digitada = false;
        }
        (normal, sai)
    }

    /// A classificacao do IBS/CBS que o cadastro tem para o produto que esta' na nota sem ela (digitado, ou de um rascunho
    /// anterior a ela): vazia, a nota sairia com a tributacao integral, e o cadastro diz outra coisa. Quem quer a integral
    /// digita 000001.
    #[must_use]
    pub fn class_trib_que_falta(&self, i: &ItemNfe) -> Option<String> {
        if !i.class_trib.trim().is_empty() {
            return None;
        }
        self.class_trib_de(i)
    }

    /// A classificacao do IBS/CBS que o cadastro tem para o codigo e o NCM do produto da nota.
    #[must_use]
    pub fn class_trib_de(&self, i: &ItemNfe) -> Option<String> {
        self.o_mesmo(&Produto::do_item(i))
            .map(|q| q.class_trib.clone())
            .filter(|c| !c.is_empty())
    }

    /// Os produtos da nota com outra classificacao que a do cadastro (a nota anterior usada como modelo, ou digitada): a posicao e a
    /// frase. Vazia no cadastro (nunca posta, ou apagada em Produtos) vale a tributacao integral.
    #[must_use]
    pub fn classificacoes_diferentes(
        &self,
        itens: &[ItemNfe],
        c: &ContextoNfe,
    ) -> Vec<(usize, String)> {
        if !leva_o_grupo(c) {
            return Vec::new();
        }
        let diferente = |i: &ItemNfe| {
            let da_nota = i.class_trib.trim();
            let nome = i.descricao.trim();
            let que_saiu = || {
                let saiu = i.class_trib_que_saiu.trim();
                (da_nota.is_empty() && !matches!(saiu, "" | INTEGRAL)).then(|| format!(
                    "{nome}: a classificação do IBS/CBS {saiu} veio com o produto e saiu, porque o código ou o NCM mudou na nota. Ele sai com a integral ({INTEGRAL}). Confira qual vale para esta venda."
                ))
            };
            let Some(p) = self.o_mesmo(&Produto::do_item(i)) else {
                // o NCM trocado na nota: a classificacao guardada e' do outro NCM e nao vem para ela
                if !da_nota.is_empty() {
                    return None;
                }
                let codigo = sem_acento(i.codigo.trim());
                let p = (self.produtos.iter())
                    .find(|q| !codigo.is_empty() && sem_acento(q.codigo.trim()) == codigo)
                    .filter(|q| !matches!(q.class_trib.as_str(), "" | INTEGRAL));
                if let Some(p) = p {
                    return Some(format!(
                        "{nome}: em Produtos ele está com outro NCM ({}) e a classificação do IBS/CBS {}, que não vale para o NCM da nota. Ela sai com a integral ({INTEGRAL}). Confira qual vale para esta venda.",
                        p.ncm, p.class_trib
                    ));
                }
                return que_saiu();
            };
            let do_cadastro = &p.class_trib;
            match do_cadastro.as_str() {
                // os dois vazios: a que veio com o produto pode ter saido na digitacao
                c if c == da_nota => que_saiu(),
                "" if da_nota == INTEGRAL => None,
                "" => {
                    let guarda = if i.guardar {
                        " Autorizada a nota, ela fica guardada em Produtos."
                    } else {
                        ""
                    };
                    Some(format!(
                        "{nome}: a nota leva a classificação do IBS/CBS {da_nota}, e o cadastro não tem nenhuma (vale a integral, {INTEGRAL}). Confira qual vale para esta venda.{guarda}"
                    ))
                }
                c => Some(format!(
                    "{nome}: a nota leva a classificação do IBS/CBS {da_nota}, e a do cadastro é {c}. Confira qual vale para esta venda."
                )),
            }
        };
        (itens.iter().enumerate())
            .filter_map(|(n, i)| Some((n, diferente(i)?)))
            .collect()
    }

    fn iguais(&self, p: &Produto) -> bool {
        self.produtos.iter().any(|q| q == p)
    }
}

// ------------------------------------------------------------------------------------- o cadastro comum da aplicacao

/// O comportamento do ICMS que o codigo diz, quando o codigo e' do regime (CRT) da configuracao. Codigo de outro regime,
/// ou fora das escolhas da tela: `None` (a tela o mostra como codigo escolhido a mao).
fn icms_do_codigo(codigo: &str, crt: u8) -> Option<Icms> {
    opcoes_de_icms(crt)
        .iter()
        .copied()
        .find(|i| i.codigo(crt) == Some(codigo))
}

/// O decimal do cadastro (`15.9`, `18.0000`) com no maximo 2 casas e virgula; com casa diferente de zero depois da segunda,
/// `None` (a tela trabalha com centavos e nao arredonda calada).
fn duas_casas(decimal: &str) -> Option<String> {
    let d = decimal.trim();
    match d.split_once('.') {
        Some((_, f)) if f.len() > 2 && f[2..].bytes().any(|b| b != b'0') => None,
        Some((i, f)) => Some(format!("{i},{}", &f[..f.len().min(2)])),
        None => Some(d.to_string()),
    }
}

/// O codigo que o cadastro comum aceita a partir do texto da tela: sem caractere de controle, barra trocada por hifen
/// (a barra e' recusada pelo cadastro), ate 60 caracteres. Sem codigo, a descricao faz as vezes dele (o produto sem
/// codigo era achado pela descricao).
#[must_use]
pub fn codigo_para_o_cadastro(codigo: &str, descricao: &str) -> String {
    let fonte = if codigo.trim().is_empty() {
        descricao
    } else {
        codigo
    };
    let limpo: String = fonte
        .chars()
        .filter(|c| !c.is_control())
        .map(|c| if matches!(c, '/' | '\\') { '-' } else { c })
        .collect();
    limpo
        .trim()
        .chars()
        .take(60)
        .collect::<String>()
        .trim()
        .to_string()
}

/// O Imposto Seletivo do cadastro comum como a tela o digita (virgula decimal).
fn seletivo_da_tela(g: &SeletivoDoProduto) -> SeletivoDoItem {
    let numero = |t: &str| t.replace('.', ",");
    // a mascara do dinheiro apaga o zero, e o zero litro e' resposta
    let litros = Some(decimal_para_dinheiro(&g.litros_alcool)).filter(|l| !l.is_empty());
    SeletivoDoItem {
        classe: g.cclass_trib_is.clone(),
        classe_regular: g.cclass_trib_is_reg.clone(),
        teor: numero(&g.p_alcool),
        aliquota: numero(&g.p_is),
        litros: litros.unwrap_or_else(|| g.litros_alcool.clone()),
        ..SeletivoDoItem::default()
    }
}

/// O dia em Brasilia: das 21h a' meia-noite o dia UTC ja' e' o seguinte, e as tabelas valem pelo dia daqui.
pub(super) fn dia_em_brasilia(agora: chrono::DateTime<chrono::Utc>) -> chrono::NaiveDate {
    agora
        .with_timezone(&rustnf::nfse::base::brasilia())
        .date_naive()
}

/// O numero digitado sem os zeros a' direita da virgula.
fn sem_zeros(texto: &str) -> String {
    let t = texto.trim();
    if t.contains([',', '.']) {
        t.trim_end_matches('0').trim_end_matches([',', '.']).into()
    } else {
        t.into()
    }
}

/// O Imposto Seletivo da tela no cadastro comum; sem a situacao, nada se guarda (o resto depende dela).
fn seletivo_do_cadastro(s: &SeletivoDoItem) -> Option<SeletivoDoProduto> {
    let texto = |t: &str| t.trim().to_string();
    (!s.classe.trim().is_empty()).then(|| SeletivoDoProduto {
        cclass_trib_is: texto(&s.classe),
        cclass_trib_is_reg: texto(&s.classe_regular),
        // `5,20` e' 5,2: o cadastro recusa a segunda casa, mesmo zero
        p_alcool: sem_zeros(&s.teor),
        p_is: texto(&s.aliquota),
        // CALADO-OK: o que nao se le vai como digitado, e o cadastro recusa dizendo o campo
        litros_alcool: quantidade_com_milhar(&s.litros).unwrap_or_else(|| texto(&s.litros)),
    })
}

impl Produto {
    /// O produto da tela que o cadastro comum diz. O comportamento do ICMS sai do codigo quando o codigo e' do regime
    /// (`crt` da `[nfe]`); senao o codigo fica como escolhido a mao. O PIS da tela e' o CST do PIS (ou da COFINS).
    #[must_use]
    pub fn do_cadastro(p: &ProdutoDoCadastro, crt: u8) -> Self {
        let mut fixado = Fixado {
            cfop: (!p.cfop.is_empty()).then(|| p.cfop.clone()),
            pis_cst: p.pis.as_ref().or(p.cofins.as_ref()).map(|g| g.cst.clone()),
            ..Fixado::default()
        };
        let mut origem_mercadoria = 0;
        if let Some(g) = &p.icms {
            origem_mercadoria = g.orig.unwrap_or(0);
            if !g.codigo.is_empty() {
                match icms_do_codigo(&g.codigo, crt) {
                    Some(i) => fixado.icms = Some(i),
                    None => fixado.icms_codigo = Some(g.codigo.clone()),
                }
                fixado.aliquota_icms = duas_casas(&g.p_icms).unwrap_or_else(|| g.p_icms.clone());
            }
        }
        Self {
            codigo: p.codigo.clone(),
            descricao: p.descricao.clone(),
            unidade: p.unidade.clone(),
            valor: if p.valor_unitario.is_empty() {
                String::new()
            } else {
                // sempre com os centavos (`15` e `15.9` viram `15,00` e `15,90`), como a tela os digita
                duas_casas(&p.valor_unitario)
                    .map(|v| {
                        let (i, f) = v.split_once(',').unwrap_or((&v, ""));
                        formatar_dinheiro(&format!("{i},{f:0<2}"))
                    })
                    // com mais de 2 casas (combustivel, `5.899`) o valor aparece inteiro; a tela nao o arredonda
                    .unwrap_or_else(|| p.valor_unitario.trim().replace('.', ","))
            },
            ncm: p.ncm.clone(),
            cest: p.cest.clone(),
            origem_mercadoria,
            origem: if p.producao_propria {
                Origem::Fabricou
            } else {
                Origem::Revende
            },
            fixado,
            extipi: p.extipi.clone(),
            seletivo: p
                .seletivo
                .as_ref()
                .map(seletivo_da_tela)
                // CALADO-OK: produto sem resposta do Imposto Seletivo: a tela mostra a pergunta em branco
                .unwrap_or_default(),
            class_trib: p
                .ibscbs
                .as_ref()
                .map(|g| g.cclass_trib.clone())
                // CALADO-OK: sem classificacao vale 000001, e a tela o diz embaixo do campo vazio
                .unwrap_or_default(),
        }
    }

    /// O cadastro comum que este produto da tela vira, sobre o que ja estava gravado (`base`): o que a tela nao mostra
    /// (GTIN, cBenef, aliquotas do PIS e da COFINS) fica como estava, e um grupo que a pessoa nao mexeu
    /// tambem (o ICMS, o PIS e a COFINS so' sao refeitos quando a escolha da tela mudou; o valor, quando o valor mudou).
    #[must_use]
    pub fn para_cadastro(
        &self,
        codigo: String,
        base: Option<&ProdutoDoCadastro>,
        crt: u8,
    ) -> ProdutoDoCadastro {
        let antes = base.map(|b| Self::do_cadastro(b, crt));
        let mut c = base.cloned().unwrap_or_default();
        c.codigo = codigo;
        c.descricao = self.descricao.trim().to_string();
        let ncm_antes = std::mem::take(&mut c.ncm);
        c.unidade = self.unidade.trim().to_uppercase();
        c.ncm = self.ncm.chars().filter(char::is_ascii_digit).collect();
        c.cest = self.cest.chars().filter(char::is_ascii_digit).collect();
        if antes.as_ref().map(|a| &a.valor) != Some(&self.valor) {
            c.valor_unitario = dinheiro_para_decimal(&self.valor).unwrap_or_default();
        }
        c.producao_propria = self.origem == Origem::Fabricou;
        c.cfop = self.fixado.cfop.clone().unwrap_or_default();
        // a tela so' mostra a excecao da TIPI e a resposta no produto da lista do Imposto Seletivo: nos outros fica o do cadastro,
        // que e' do NCM dele
        let dia = dia_do_cadastro(dia_em_brasilia(chrono::Utc::now()));
        if sujeito(&self.para_item(), dia) {
            c.extipi = self.extipi.trim().to_string();
            // so' refeito quando a pessoa mexeu nele, como o ICMS
            if c.ncm != ncm_antes || antes.as_ref().map(|a| &a.seletivo) != Some(&self.seletivo) {
                c.seletivo = seletivo_do_cadastro(&so_o_que_vale(&self.para_item(), dia));
            }
        } else if c.ncm != ncm_antes {
            c.extipi.clear();
            c.seletivo = None;
        }
        if antes.as_ref().map(|a| &a.class_trib) != Some(&self.class_trib) {
            let classe = self.class_trib.trim();
            c.ibscbs = (!classe.is_empty()).then(|| IbsCbsDoProduto {
                // CALADO-OK: a classificacao incompleta vai como digitada, e o cadastro a recusa dizendo o campo
                cst: classe.get(..3).unwrap_or(classe).to_string(),
                cclass_trib: classe.to_string(),
            });
        }
        let icms_igual = antes.as_ref().is_some_and(|a| {
            a.origem_mercadoria == self.origem_mercadoria
                && a.fixado.icms == self.fixado.icms
                && a.fixado.icms_codigo == self.fixado.icms_codigo
                && a.fixado.aliquota_icms == self.fixado.aliquota_icms
        });
        if !icms_igual {
            let codigo = self
                .fixado
                .icms_codigo
                .as_ref()
                .map(|c| c.trim().to_string())
                .filter(|c| !c.is_empty())
                .or_else(|| {
                    self.fixado
                        .icms
                        .and_then(|i| i.codigo(crt))
                        .map(str::to_string)
                })
                .unwrap_or_default();
            c.icms = (!codigo.is_empty() || self.origem_mercadoria != 0).then(|| IcmsDoProduto {
                orig: Some(self.origem_mercadoria),
                p_icms: if codigo.is_empty() {
                    String::new()
                } else {
                    self.fixado.aliquota_icms.trim().to_string()
                },
                codigo,
            });
        }
        if antes.as_ref().map(|a| &a.fixado.pis_cst) != Some(&self.fixado.pis_cst) {
            let g = self
                .fixado
                .pis_cst
                .as_ref()
                .map(|c| c.trim().to_string())
                .filter(|c| !c.is_empty())
                .map(|cst| PisCofinsDoProduto {
                    cst,
                    aliquota: String::new(),
                });
            c.pis.clone_from(&g);
            c.cofins = g;
        }
        c
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn cafe() -> Produto {
        Produto {
            codigo: "C1".into(),
            descricao: "Cafe torrado 500g".into(),
            valor: "15,90".into(),
            ncm: "09012100".into(),
            ..Produto::default()
        }
    }

    #[test]
    fn ida_e_volta_guarda_tudo_inclusive_o_detalhe_fixado() {
        let mut c = Cadastro::default();
        let mut p = cafe();
        p.fixado = Fixado {
            icms: Some(Icms::Tributado),
            aliquota_icms: "18".into(),
            cfop: Some("5102".into()),
            icms_codigo: None,
            pis_cst: Some("01".into()),
        };
        assert_eq!(c.guardar(p), Guardado::Novo);
        let lido = Cadastro::ler(&c.codificar());
        assert_eq!(lido.aviso, None);
        assert_eq!(lido.cadastro, c);
        assert!(String::from_utf8(c.codificar())
            .unwrap()
            .contains("\"versao\": 1"));
    }

    #[test]
    fn arquivo_ruim_vira_lista_vazia_com_aviso_e_nunca_panico() {
        for ruim in [
            &b""[..],
            b"{ nao e json",
            b"[1,2]",
            b"{\"produtos\":[]}",
            b"{\"versao\":2,\"produtos\":[]}",
            &[0xff, 0xfe, 0x00],
            b"{\"versao\":1,\"produtos\":[1,2]}",
        ] {
            let l = Cadastro::ler(ruim);
            assert!(l.cadastro.produtos.is_empty());
            assert_eq!(l.aviso.as_deref(), Some(AVISO_ARQUIVO_RUIM));
        }
        let enorme = vec![b' '; (LIMITE + 1) as usize];
        assert!(Cadastro::ler(&enorme).aviso.is_some());
        // versao certa com produto parcial: o que falta fica no padrao
        let l = Cadastro::ler(b"{\"versao\":1,\"produtos\":[{\"descricao\":\"x\"}]}");
        assert_eq!(l.aviso, None);
        assert_eq!(l.cadastro.produtos[0].unidade, "UN");
    }

    #[test]
    fn a_busca_acha_por_descricao_sem_acento_codigo_e_ncm() {
        let mut c = Cadastro::default();
        let _ = c.guardar(cafe());
        let _ = c.guardar(Produto {
            codigo: "F9".into(),
            descricao: "Filtro de papel 103".into(),
            ncm: "48119090".into(),
            ..Produto::default()
        });
        assert_eq!(c.buscar("CAFÉ", 10).len(), 1);
        assert_eq!(c.buscar("cafe 500", 10)[0].codigo, "C1");
        assert_eq!(c.buscar("f9", 10)[0].descricao, "Filtro de papel 103");
        assert_eq!(c.buscar("4811", 10).len(), 1);
        assert_eq!(c.buscar("", 10).len(), 2);
        assert_eq!(c.buscar("", 1).len(), 1);
        assert!(c.buscar("nada disso", 10).is_empty());
    }

    /// P2 5.2 (varredura de 15/12): a migracao le a lista inteira; so' a lista da tela corta no maximo (com aviso).
    #[test]
    fn a_migracao_le_todos_os_produtos() {
        let mut c = Cadastro::default();
        for i in 0..=MAXIMO {
            c.produtos.push(Produto {
                codigo: format!("P{i}"),
                descricao: "x".into(),
                ..Produto::default()
            });
        }
        let bytes = c.codificar();
        let tela = Cadastro::ler(&bytes);
        assert_eq!(tela.cadastro.produtos.len(), MAXIMO);
        assert!(tela.aviso.is_some());
        let tudo = Cadastro::ler_tudo(&bytes);
        assert_eq!(tudo.cadastro.produtos.len(), MAXIMO + 1);
        assert!(tudo.aviso.is_none());
    }

    #[test]
    fn guardar_troca_o_do_mesmo_codigo_e_acrescenta_o_novo() {
        let mut c = Cadastro::default();
        assert_eq!(c.guardar(cafe()), Guardado::Novo);
        let mut mais_caro = cafe();
        mais_caro.valor = "17,00".into();
        assert_eq!(c.guardar(mais_caro), Guardado::Trocado);
        assert_eq!(c.produtos.len(), 1);
        assert_eq!(c.produtos[0].valor, "17,00");
        // sem codigo: a mesma descricao e' o mesmo produto
        let sem_codigo = Produto {
            descricao: "Sacola".into(),
            ncm: "39232190".into(),
            ..Produto::default()
        };
        assert_eq!(c.guardar(sem_codigo.clone()), Guardado::Novo);
        assert_eq!(c.guardar(sem_codigo), Guardado::Trocado);
        assert_eq!(c.produtos.len(), 2);
        assert!(c.apagar(5).is_none());
        assert_eq!(c.apagar(0).unwrap().codigo, "C1");
        assert_eq!(c.produtos.len(), 1);
    }

    #[test]
    fn o_produto_vira_item_e_o_item_volta_a_ser_produto() {
        let mut p = cafe();
        p.fixado.cfop = Some("5949".into());
        let item = p.para_item();
        assert!(item.do_cadastro);
        assert_eq!(item.quantidade, "1");
        assert_eq!(item.cfop.as_deref(), Some("5949"));
        assert_eq!(item.valor, "15,90");
        assert_eq!(Produto::do_item(&item), p);
    }

    #[test]
    fn o_comportamento_do_icms_sai_do_codigo_so_no_regime_dele() {
        let com = |codigo: &str| ProdutoDoCadastro {
            codigo: "C1".into(),
            icms: Some(IcmsDoProduto {
                codigo: codigo.into(),
                orig: None,
                p_icms: String::new(),
            }),
            ..ProdutoDoCadastro::default()
        };
        for (codigo, crt, icms, manual) in [
            ("102", 1, Some(Icms::SemDestaque), None),
            ("500", 4, Some(Icms::JaCobradoAntes), None),
            ("60", 3, Some(Icms::JaCobradoAntes), None),
            ("40", 2, Some(Icms::Isento), None),
            // codigo de outro regime: fica como escolhido a mao (a biblioteca o recusa na nota, nada e' trocado calado)
            ("60", 1, None, Some("60")),
            ("102", 3, None, Some("102")),
            ("20", 3, None, Some("20")),
            ("102", 0, None, Some("102")),
        ] {
            let p = Produto::do_cadastro(&com(codigo), crt);
            assert_eq!(
                (p.fixado.icms, p.fixado.icms_codigo.as_deref()),
                (icms, manual),
                "{codigo} crt {crt}"
            );
            // e volta ao mesmo codigo
            let de_volta = p.para_cadastro("C1".into(), None, crt);
            assert_eq!(de_volta.icms.unwrap().codigo, codigo, "{codigo} crt {crt}");
        }
    }

    #[test]
    fn o_valor_do_cadastro_vira_dinheiro_sem_arredondar() {
        for (decimal, tela) in [
            ("15.9", "15,90"),
            ("15", "15,00"),
            ("1234.5", "1.234,50"),
            ("15.9000", "15,90"),
            ("15.9001", "15,9001"),
            ("", ""),
        ] {
            let p = ProdutoDoCadastro {
                valor_unitario: decimal.into(),
                ..ProdutoDoCadastro::default()
            };
            assert_eq!(Produto::do_cadastro(&p, 1).valor, tela, "{decimal}");
        }
        assert_eq!(codigo_para_o_cadastro("CX/12\\a", "x"), "CX-12-a");
        assert_eq!(codigo_para_o_cadastro("  ", " Sacola  "), "Sacola");
        assert_eq!(codigo_para_o_cadastro("", &"a".repeat(80)).len(), 60);
    }

    #[test]
    fn produto_novo_da_nota_entra_se_marcado_e_completo() {
        let mut c = Cadastro::default();
        let _ = c.guardar(cafe());
        let novo = ItemNfe {
            codigo: "N1".into(),
            descricao: "Moedor".into(),
            ncm: "8210.00.90".into(),
            valor: "50,00".into(),
            ..ItemNfe::default()
        };
        let desmarcado = ItemNfe {
            guardar: false,
            ..novo.clone()
        };
        let sem_ncm = ItemNfe {
            ncm: String::new(),
            ..novo.clone()
        };
        let igual = cafe().para_item();
        let novos = c.novos_da_nota(&[novo, desmarcado, sem_ncm, igual]);
        assert_eq!(novos.len(), 1);
        assert_eq!(novos[0].codigo, "N1");
        assert_eq!(novos[0].ncm, "82100090", "o NCM guarda só os dígitos");
        // o do cadastro que a pessoa editou na nota (outro preco) entra para atualizar
        let mut editado = cafe().para_item();
        editado.valor = "19,90".into();
        assert_eq!(c.novos_da_nota(&[editado]).len(), 1);
    }
}
