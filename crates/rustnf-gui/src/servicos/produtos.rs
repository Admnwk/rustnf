// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O cadastro de produtos da janela (tela Produtos, Nova NF-e e Caixa) e' o cadastro COMUM da aplicacao,
//! `<pasta>/cadastros/produtos.json`: o mesmo que `rustnf produtos`, a API (`/produtos`) e o `rustnf mcp` usam, gravado
//! por `rustnf_app::cadastros` sob a trava da pasta de notas (quem confere cada campo e' ele). Aqui so' se le e se grava
//! pela traducao de `modelo::nfe_produtos`, e se passa ao cadastro comum, uma vez, o arquivo antigo da janela
//! (`<pasta>/produtos.json`), que depois ganha o nome `produtos.json.migrado` e fica guardado. Tudo bloqueia (disco):
//! quem chama roda fora da linha da tela.

use std::collections::BTreeMap;
use std::io::Read as _;
use std::path::Path;
use std::sync::{Mutex, MutexGuard};

use rustnf_app::cadastros::{Cadastros, Conjunto, Modo, Produto as ProdutoDoCadastro};
use rustnf_app::config::Config;
use rustnf_app::erro::Erro;
use rustnf_app::notas::sem_acento;

use super::{ErroTela, Servicos};
use crate::modelo::cadastro_form::erro_geral;
use crate::modelo::nfe_produtos::{
    self, codigo_para_o_cadastro, Cadastro, Lido, Produto, ARQUIVO_MIGRADO,
};

/// Uma passagem do arquivo antigo de cada vez (a Nova NF-e, o Caixa e a tela Produtos leem o cadastro ao mesmo tempo).
static MIGRANDO: Mutex<()> = Mutex::new(());

/// O aviso da passagem do arquivo antigo de cada pasta, ate' a proxima leitura o levar a' tela: quem grava pode ser o
/// primeiro a passar o arquivo, e nao tem onde mostra-lo.
static AVISO_A_MOSTRAR: Mutex<BTreeMap<String, String>> = Mutex::new(BTreeMap::new());

/// O que a janela diz do arquivo antigo que nao pode ser lido.
pub(super) const AVISO_ANTIGO_ILEGIVEL: &str = "O arquivo antigo de produtos do programa para Windows (produtos.json, na pasta de notas) está ilegível: os produtos dele não passaram para o cadastro, e ele não foi mexido.";

/// A chave com que o cadastro compara dois codigos: sem diferenca de maiusculas e de acentos.
fn chave(codigo: &str) -> String {
    sem_acento(codigo.trim())
}

/// O cadastro comum da configuracao: `None` sem pasta de notas; o erro em palavras se a pasta nao abre.
fn conjunto(config: &Config) -> Option<Result<Conjunto<ProdutoDoCadastro>, String>> {
    let pasta = config.notas.pasta.trim();
    if pasta.is_empty() {
        return None;
    }
    Some(
        Cadastros::abrir(pasta)
            .map(|c| c.conjunto())
            .map_err(|e| erro_geral(&e.mensagem())),
    )
}

/// O codigo para um produto sem codigo: o que sai da descricao, e, se outro produto (de outra descricao) ja o usa, com um
/// numero no fim. Um produto de mesma descricao e' o mesmo produto (como a janela sempre achou o produto sem codigo).
fn codigo_livre(descricao: &str, existentes: &[ProdutoDoCadastro]) -> String {
    let base = codigo_para_o_cadastro("", descricao);
    let ocupado = |codigo: &str| {
        existentes
            .iter()
            .any(|e| chave(&e.codigo) == chave(codigo) && chave(&e.descricao) != chave(descricao))
    };
    if !ocupado(&base) {
        return base;
    }
    (2..)
        .map(|n| {
            let sufixo = format!(" {n}");
            let raiz: String = base.chars().take(60 - sufixo.len()).collect();
            format!("{}{sufixo}", raiz.trim_end())
        })
        .find(|c| !ocupado(c))
        .unwrap_or(base)
}

/// O aviso da passagem que parou no meio. O produto que ja' entrou com outro codigo nao entra de novo: ou se avisa agora, ou nunca.
pub(super) fn aviso_da_parada(recusados: &[String], trocados: &[String]) -> String {
    let trocou = if trocados.is_empty() {
        String::new()
    } else {
        format!(
            " O cadastro não aceita barra no código; já entraram com outro código: {}.",
            trocados.join("; ")
        )
    };
    format!(
        "Os produtos do programa para Windows ainda não passaram todos para o cadastro: a pasta de notas não gravou ({}). Nada se perdeu: o programa tenta de novo na próxima vez que abrir os produtos.{trocou}",
        recusados.join("; ")
    )
}

/// Le o arquivo antigo da pasta ate o limite; `None` se nao le ou passa do limite.
fn ler_antigo(caminho: &Path) -> Option<Vec<u8>> {
    let arquivo = std::fs::File::open(caminho).ok()?;
    let mut bytes = Vec::new();
    arquivo
        .take(nfe_produtos::LIMITE + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    (bytes.len() as u64 <= nfe_produtos::LIMITE).then_some(bytes)
}

/// Passa os produtos do arquivo antigo da janela ao cadastro comum e renomeia o arquivo. O que o cadastro comum ja tem
/// (mesmo codigo) fica como esta. Devolve o aviso para a tela quando algo nao saiu como o esperado: codigo trocado,
/// produto recusado, arquivo ilegivel ou que nao se renomeou.
fn migrar(pasta: &str, conj: &Conjunto<ProdutoDoCadastro>, crt: u8) -> Option<String> {
    let antigo = Path::new(pasta).join(nfe_produtos::ARQUIVO);
    if !antigo.exists() {
        return None;
    }
    let _vez = MIGRANDO
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    // outra leitura pode ter passado o arquivo enquanto esta esperava a vez
    if !antigo.exists() {
        return None;
    }
    let lido = match ler_antigo(&antigo) {
        Some(bytes) => Cadastro::ler_tudo(&bytes),
        None => return Some(AVISO_ANTIGO_ILEGIVEL.into()),
    };
    if lido.aviso.as_deref() == Some(nfe_produtos::AVISO_ARQUIVO_RUIM) {
        return Some(AVISO_ANTIGO_ILEGIVEL.into());
    }
    let mut existentes = match conj.listar("") {
        Ok(l) => l,
        Err(e) => return Some(erro_geral(&e.mensagem())),
    };
    let (mut trocados, mut recusados, mut tomados) = (Vec::new(), Vec::new(), Vec::new());
    let mut nao_gravou = false;
    for p in &lido.cadastro.produtos {
        let original = p.codigo.trim();
        let codigo = if original.is_empty() {
            codigo_livre(&p.descricao, &existentes)
        } else {
            codigo_para_o_cadastro(original, &p.descricao)
        };
        // o cadastro comum vence: o produto que ele ja tem nao e' trocado pelo do arquivo antigo
        if let Some(e) = (existentes.iter()).find(|e| chave(&e.codigo) == chave(&codigo)) {
            // com outra descricao e' outro produto: quem tomou o codigo pode ter sido criado com a passagem parada no meio
            if chave(&e.descricao) != chave(&p.descricao) {
                tomados.push(format!("{codigo}, {}", p.descricao.trim()));
            }
            continue;
        }
        match conj.gravar(p.para_cadastro(codigo.clone(), None, crt), Modo::Criar) {
            Ok(g) => {
                if !original.is_empty() && g.codigo != original {
                    trocados.push(format!("{original} → {}", g.codigo));
                }
                existentes.push(g);
            }
            Err(e) => {
                // a recusa do produto e' definitiva; a pasta ocupada ou o disco cheio, nao
                let m = e.mensagem();
                nao_gravou = !m.contains("nao gravado") && !m.contains("ja existe");
                recusados.push(format!("{}: {}", p.descricao, erro_geral(&m)));
                if nao_gravou {
                    // cada produto esperaria a trava da pasta de novo: com muitos, a tela ficaria minutos parada
                    break;
                }
            }
        }
    }
    if nao_gravou {
        // o arquivo antigo fica: a proxima leitura passa o que faltou (o que ja' entrou nao entra de novo)
        return Some(aviso_da_parada(&recusados, &trocados));
    }
    // renomeia sempre (o arquivo fica guardado): se ficasse, um produto apagado do cadastro voltaria na leitura seguinte
    let renomeou = std::fs::rename(&antigo, Path::new(pasta).join(ARQUIVO_MIGRADO)).is_ok();
    let mut partes = Vec::new();
    // o arquivo acima do maximo passou so' os primeiros: o resto segue no arquivo antigo guardado
    if let Some(cortou) = &lido.aviso {
        partes.push(format!(
            "{cortou} Os demais ficaram no arquivo antigo, guardado como {ARQUIVO_MIGRADO} na pasta de notas."
        ));
    }
    if !trocados.is_empty() {
        partes.push(format!(
            "O cadastro não aceita barra no código: {} {} trocado ({}).",
            trocados.len(),
            if trocados.len() == 1 {
                "código foi"
            } else {
                "códigos foram"
            },
            trocados.join("; ")
        ));
    }
    if !recusados.is_empty() {
        partes.push(format!(
            "{} do arquivo antigo não {} no cadastro: {}. O arquivo antigo ficou guardado como {ARQUIVO_MIGRADO} na pasta de notas.",
            if recusados.len() == 1 {
                "1 produto".to_string()
            } else {
                format!("{} produtos", recusados.len())
            },
            if recusados.len() == 1 {
                "entrou"
            } else {
                "entraram"
            },
            recusados.join("; ")
        ));
    }
    if !tomados.is_empty() {
        partes.push(format!(
            "{} porque o cadastro já tem outro produto com o mesmo código: {}. Se ainda o vende, cadastre-o com outro código. O arquivo antigo ficou guardado como {ARQUIVO_MIGRADO} na pasta de notas.",
            if tomados.len() == 1 {
                "1 produto do arquivo antigo não entrou".to_string()
            } else {
                format!("{} produtos do arquivo antigo não entraram", tomados.len())
            },
            tomados.join("; ")
        ));
    }
    if !renomeou {
        partes.push(format!(
            "Não foi possível renomear o arquivo antigo (produtos.json) para {ARQUIVO_MIGRADO}: feche o programa que o usa. Enquanto ele estiver lá, um produto apagado do cadastro pode voltar."
        ));
    }
    (!partes.is_empty()).then(|| {
        format!(
            "Os produtos do programa para Windows passaram para o cadastro comum (o mesmo da linha de comando e do assistente). {}",
            partes.join(" ")
        )
    })
}

/// Passa o arquivo antigo ([`migrar`]) e deixa o aviso para a proxima leitura.
fn passar_o_antigo(pasta: &str, conj: &Conjunto<ProdutoDoCadastro>, crt: u8) {
    if let Some(aviso) = migrar(pasta, conj, crt) {
        let mut avisos = avisos();
        // o arquivo que nao se renomeou passa de novo, ja' sem codigo a trocar: o aviso nao lido fica
        let espera = avisos.entry(pasta.to_string()).or_default();
        if !espera.contains(&aviso) {
            *espera = format!("{espera} {aviso}").trim().to_string();
        }
    }
}

/// Os avisos que esperam a leitura.
fn avisos() -> MutexGuard<'static, BTreeMap<String, String>> {
    AVISO_A_MOSTRAR
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// O cadastro que o produto da nota grava e o codigo que ele substitui, pela lista como esta' no arquivo. A nota nao troca a
/// classificacao do IBS/CBS que o arquivo tem (outro programa pode te-la gravado depois da leitura da tela): quem a troca ou
/// tira e' a tela Produtos.
fn da_nota(
    mut p: Produto,
    lista: &[ProdutoDoCadastro],
    crt: u8,
) -> (ProdutoDoCadastro, Option<String>) {
    let codigo = if p.codigo.trim().is_empty() {
        codigo_livre(&p.descricao, lista)
    } else {
        p.codigo.trim().to_string()
    };
    let atual = lista.iter().find(|e| chave(&e.codigo) == chave(&codigo));
    if let Some(a) = atual.map(|a| Produto::do_cadastro(a, crt)) {
        if !a.class_trib.is_empty() && a.ncm == p.ncm {
            p.class_trib = a.class_trib;
        }
    }
    let substitui = atual.map(|a| a.codigo.clone());
    (p.para_cadastro(codigo, atual, crt), substitui)
}

/// O cadastro que a edicao grava e o codigo que ele substitui, pela lista como esta' no arquivo; ou por que nao grava.
fn decidir(
    novo: &Produto,
    anterior: Option<&Produto>,
    lista: &[ProdutoDoCadastro],
    crt: u8,
) -> Result<(ProdutoDoCadastro, Option<String>), String> {
    let com = |c: &str| lista.iter().find(|e| chave(&e.codigo) == chave(c));
    let atual = match anterior {
        None => None,
        Some(a) => {
            let atual = com(&a.codigo).filter(|e| Produto::do_cadastro(e, crt) == *a);
            Some(atual.ok_or(
                "Este produto mudou no cadastro enquanto você o editava (por uma nota, pela linha de comando ou pelo assistente). Cancele, abra-o de novo e refaça a mudança.",
            )?)
        }
    };
    let codigo = match (novo.codigo.trim(), atual) {
        ("", Some(a)) => a.codigo.clone(),
        ("", None) => codigo_livre(&novo.descricao, lista),
        (c, _) => c.to_string(),
    };
    let mesmo = atual.is_some_and(|a| chave(&a.codigo) == chave(&codigo));
    if let Some(outro) = com(&codigo).filter(|_| !mesmo) {
        return Err(format!(
            "O código {} já é de \"{}\". Escolha outro código, ou edite aquele produto.",
            outro.codigo, outro.descricao
        ));
    }
    let item = novo.para_cadastro(codigo, atual, crt);
    Ok((item, atual.map(|a| a.codigo.clone())))
}

impl Servicos {
    /// Le o cadastro de produtos (o comum, da pasta de notas), como a tela o ve. Sem pasta: vazio, sem aviso; cadastro
    /// ilegivel: vazio, com o aviso. Na primeira leitura, o arquivo antigo da janela passa ao cadastro comum.
    #[must_use]
    pub fn ler_produtos(&self, config: &Config) -> Lido {
        let conj = match conjunto(config) {
            None => {
                return Lido {
                    cadastro: Cadastro::default(),
                    aviso: None,
                    lida: true,
                }
            }
            Some(Err(t)) => {
                return Lido {
                    cadastro: Cadastro::default(),
                    aviso: Some(t),
                    lida: false,
                }
            }
            Some(Ok(c)) => c,
        };
        let crt = config.nfe.crt;
        let pasta = config.notas.pasta.trim();
        passar_o_antigo(pasta, &conj, crt);
        match conj.listar("") {
            Ok(lista) => Lido {
                cadastro: Cadastro {
                    produtos: lista.iter().map(|p| Produto::do_cadastro(p, crt)).collect(),
                },
                aviso: avisos().remove(pasta),
                lida: true,
            },
            Err(e) => Lido {
                cadastro: Cadastro::default(),
                aviso: Some(erro_geral(&e.mensagem())),
                lida: false,
            },
        }
    }

    /// Guarda produtos da tela no cadastro comum: o de mesmo codigo e' trocado (sem perder o que a tela nao mostra), o
    /// novo e' criado; o produto sem codigo ganha o codigo da descricao. Devolve quantos entraram ou mudaram.
    ///
    /// # Errors
    ///
    /// [`ErroTela::Pasta`] sem pasta de notas; [`ErroTela::Valor`] com a recusa do cadastro (a primeira), em palavras.
    /// Os outros produtos da lista sao guardados mesmo assim.
    pub fn guardar_produtos(
        &self,
        config: &Config,
        novos: Vec<Produto>,
    ) -> Result<usize, ErroTela> {
        if novos.is_empty() {
            return Ok(0);
        }
        let conj = conjunto(config)
            .ok_or(ErroTela::Pasta)?
            .map_err(ErroTela::Valor)?;
        let crt = config.nfe.crt;
        // o arquivo antigo passa antes, para o produto dele nao voltar depois por cima deste
        passar_o_antigo(config.notas.pasta.trim(), &conj, crt);
        let (mut n, mut recusa) = (0, None);
        for p in novos {
            match conj.gravar_pela_lista(|lista| Ok(da_nota(p, lista, crt))) {
                Ok(_) => n += 1,
                Err(e) => {
                    recusa.get_or_insert_with(|| erro_geral(&e.mensagem()));
                }
            }
        }
        match recusa {
            Some(t) => Err(ErroTela::Valor(t)),
            None => Ok(n),
        }
    }

    /// Cria o produto cadastrado no Caixa e devolve o codigo dele: o proximo `P{n}` livre no arquivo, escolhido na mesma trava que
    /// grava (o que outro programa criou depois da leitura da tela nao e' trocado).
    ///
    /// # Errors
    ///
    /// [`ErroTela::Pasta`] sem pasta de notas; [`ErroTela::Valor`] se o cadastro nao se le ou nao grava.
    pub fn criar_produto(&self, config: &Config, novo: &Produto) -> Result<String, ErroTela> {
        let conj = conjunto(config)
            .ok_or(ErroTela::Pasta)?
            .map_err(ErroTela::Valor)?;
        let crt = config.nfe.crt;
        passar_o_antigo(config.notas.pasta.trim(), &conj, crt);
        let gravado = conj.gravar_pela_lista(|lista| {
            let codigo = (1..=lista.len() + 1)
                .map(|n| format!("P{n}"))
                .find(|c| lista.iter().all(|e| chave(&e.codigo) != chave(c)))
                .ok_or(Erro::Interno)?;
            Ok((novo.para_cadastro(codigo, None, crt), None))
        });
        gravado
            .map(|p| p.codigo)
            .map_err(|e| ErroTela::Valor(erro_geral(&e.mensagem())))
    }

    /// Grava o produto editado na tela Produtos, numa trava so' da pasta. `anterior` e' ele como estava ao abrir a edicao
    /// (`None` = produto novo): trocado o codigo, o que a tela nao mostra (GTIN, beneficio, IBS/CBS) vai junto. Nada muda
    /// calado: recusa o codigo de outro produto e o produto que outro programa mudou ou apagou durante a edicao. O codigo
    /// apagado na edicao continua o de antes. Devolve o produto como ficou no cadastro.
    ///
    /// # Errors
    ///
    /// [`ErroTela::Pasta`] sem pasta de notas; [`ErroTela::Valor`] com a recusa em palavras.
    pub fn salvar_produto(
        &self,
        config: &Config,
        novo: &Produto,
        anterior: Option<&Produto>,
    ) -> Result<Produto, ErroTela> {
        let conj = conjunto(config)
            .ok_or(ErroTela::Pasta)?
            .map_err(ErroTela::Valor)?;
        let crt = config.nfe.crt;
        // o arquivo antigo passa antes, para o produto dele com este codigo ser visto
        passar_o_antigo(config.notas.pasta.trim(), &conj, crt);
        let mut recusa = None;
        let gravado = conj.gravar_pela_lista(|lista| {
            decidir(novo, anterior, lista, crt).map_err(|frase| {
                recusa = Some(frase);
                Erro::Interno
            })
        });
        match (gravado, recusa) {
            (_, Some(frase)) => Err(ErroTela::Valor(frase)),
            (Err(e), None) => Err(ErroTela::Valor(erro_geral(&e.mensagem()))),
            (Ok(item), None) => Ok(Produto::do_cadastro(&item, crt)),
        }
    }

    /// Apaga o produto do cadastro comum pelo codigo exato (sem diferenca de maiusculas e de acentos). O que ja nao esta
    /// la (outro processo apagou) nao e' erro.
    ///
    /// # Errors
    ///
    /// [`ErroTela::Pasta`] sem pasta de notas; [`ErroTela::Valor`] se o cadastro nao se le ou nao grava.
    pub fn apagar_produto(&self, config: &Config, produto: &Produto) -> Result<(), ErroTela> {
        let conj = conjunto(config)
            .ok_or(ErroTela::Pasta)?
            .map_err(ErroTela::Valor)?;
        if produto.codigo.trim().is_empty() {
            return Ok(());
        }
        match conj.apagar(&produto.codigo) {
            Ok(_) | Err(Erro::NaoEncontrada(_)) => Ok(()),
            Err(e) => Err(ErroTela::Valor(erro_geral(&e.mensagem()))),
        }
    }
}
