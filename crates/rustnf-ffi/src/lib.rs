// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Ponte do rustnf para o app Android.
//!
//! O app Kotlin chama estas funcoes pelas ligacoes que o UniFFI gera. O motor roda no proprio
//! aparelho: nao ha servidor nem pareamento. Tudo fica na pasta privada do app ([`Motor::novo`]):
//! a configuracao (`rustnf.toml`), o certificado (`certificado.pfx`) e as notas (`notas/`).
//!
//! Nota sem confirmacao: quando a Sefin nao responde, o pedido fica CONGELADO em `pendente.json`, na pasta de notas
//! do ambiente (mesmo numero de DPS, mesma data e hora de emissao, mesmos dados). Enquanto ele existir, so' se sai
//! dele tentando de novo ([`Motor::reenviar_pendente`]) ou desistindo ([`Motor::desistir_pendente`]); outra nota
//! nao e' emitida. O reenvio do mesmo pedido nao duplica: se a primeira tentativa chegou, a Sefin devolve a nota.
//!
//! A senha do certificado nao fica aqui: o app a guarda cifrada pelo Android Keystore e a entrega
//! a cada chamada que precisa dela.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use rustnf::assinatura::cert_a1::{self, Certificado};
use rustnf::nfse::sefin::{Resultado, Status};
use rustnf_app::cadastros::{Cadastros, Cliente, Conjunto, Mensal, Servico};
use rustnf_app::certificado::Enderecos;
use rustnf_app::config::{Config, Emitente};
use rustnf_app::emissao::Emissor;
use rustnf_app::notas::{ErroNotas, Notas, Registro, SemResposta, Situacao};
use rustnf_app::pedido::Emitida;
use rustnf_app::segredo::Segredo;
use serde_json::Value;

uniffi::setup_scaffolding!();

const ARQUIVO_CONFIG: &str = "rustnf.toml";
const ARQUIVO_PFX: &str = "certificado.pfx";
const PASTA_NOTAS: &str = "notas";
/// Os CNPJs, um por linha, das empresas que usam `notas/producao` e `notas/restrita`; so' existe depois de uma troca.
const ARQUIVO_DONO: &str = "empresa.txt";
/// O pedido congelado da nota que ficou sem confirmacao, dentro da pasta de notas do ambiente.
const ARQUIVO_PENDENTE: &str = "pendente.json";
/// A numeracao das DPS, na pasta de notas de cada ambiente (o arquivo e' da camada de aplicacao).
const ARQUIVO_NUMERACAO: &str = "estado.json";
/// Os percentuais de tributos que saem nas notas (na raiz do app: valem nos dois ambientes).
const ARQUIVO_TRIBUTOS: &str = "tributos.json";

/// Versao do rustnf compilada no app.
#[uniffi::export]
pub fn versao() -> String {
    env!("CARGO_PKG_VERSION").to_owned()
}

/// Versao do OpenSSL ligado ao app (o mesmo que faz o mTLS com a Sefin).
#[uniffi::export]
pub fn openssl_versao() -> String {
    openssl::version::version().to_owned()
}

/// CNPJ (numerico ou alfanumerico) com digitos verificadores corretos.
#[uniffi::export]
pub fn cnpj_valido(cnpj: String) -> bool {
    rustnf::chave_dfe::cnpj_valido(&cnpj)
}

/// CPF com digitos verificadores corretos.
#[uniffi::export]
pub fn cpf_valido(cpf: String) -> bool {
    rustnf::chave_dfe::cpf_valido(&cpf)
}

/// Um municipio da tabela embutida, com o nome como a tela o mostra (`Sao Jose do Rio Preto`).
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct MunicipioAchado {
    /// Codigo IBGE de 7 digitos.
    pub codigo: String,
    pub nome: String,
    pub uf: String,
}

fn municipio_achado(m: rustnf::danfse::municipio::Municipio) -> MunicipioAchado {
    MunicipioAchado {
        codigo: m.ibge.to_owned(),
        nome: rustnf::danfse::municipio::nome_proprio(m.nome),
        uf: m.uf.to_owned(),
    }
}

/// Municipios pelo nome (sem acento, sem caixa; `uberaba mg` filtra pela UF) ou pelo inicio do codigo IBGE: os
/// nomes que comecam pelo termo vem primeiro. No maximo 30.
#[uniffi::export]
pub fn procurar_municipios(termo: String) -> Vec<MunicipioAchado> {
    rustnf::danfse::municipio::procurar(&termo, 30)
        .into_iter()
        .map(municipio_achado)
        .collect()
}

/// O municipio do codigo IBGE de 7 digitos, se constar da tabela.
#[uniffi::export]
pub fn municipio(codigo: String) -> Option<MunicipioAchado> {
    let codigo = codigo.trim();
    rustnf::danfse::municipio::buscar(codigo).map(|(nome, uf)| MunicipioAchado {
        codigo: codigo.to_owned(),
        nome: rustnf::danfse::municipio::nome_proprio(&nome),
        uf,
    })
}

/// Um codigo da Lista Nacional de Servicos (cTribNac), com a descricao oficial.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct CodigoServico {
    /// 6 digitos, sem pontos (`140101`).
    pub codigo: String,
    pub descricao: String,
}

fn codigo_servico_de(c: &rustnf::nfse::ctribnac::Codigo) -> CodigoServico {
    CodigoServico {
        codigo: c.ctribnac.clone(),
        descricao: c.descricao.clone(),
    }
}

/// Codigos de servico cuja descricao oficial tem todas as palavras do termo (sem acento, sem caixa), ou cujo
/// codigo as contem (`1401`). No maximo 40, na ordem da lista oficial.
#[uniffi::export]
pub fn procurar_codigos_servico(termo: String) -> Vec<CodigoServico> {
    if termo.trim().is_empty() {
        return Vec::new();
    }
    rustnf::nfse::ctribnac::buscar(&termo, 40)
        .into_iter()
        .map(codigo_servico_de)
        .collect()
}

/// O codigo de servico de 6 digitos, se constar da Lista Nacional.
#[uniffi::export]
pub fn codigo_servico(codigo: String) -> Option<CodigoServico> {
    rustnf::nfse::ctribnac::achar(codigo.trim()).map(codigo_servico_de)
}

/// Um motivo de cancelamento ou de substituicao: o codigo que vai no XML e o texto oficial.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct Motivo {
    pub codigo: String,
    pub texto: String,
}

fn motivos(lista: &[(&str, &str)]) -> Vec<Motivo> {
    lista
        .iter()
        .map(|(codigo, texto)| Motivo {
            codigo: (*codigo).to_owned(),
            texto: (*texto).to_owned(),
        })
        .collect()
}

/// Os motivos do cancelamento (evento 101101).
#[uniffi::export]
pub fn motivos_cancelamento() -> Vec<Motivo> {
    motivos(rustnf::nfse::eventos::MOTIVOS_CANCELAMENTO)
}

/// Os motivos da substituicao (`subst/cMotivo` da DPS substituta).
#[uniffi::export]
pub fn motivos_substituicao() -> Vec<Motivo> {
    motivos(rustnf::nfse::MOTIVOS_SUBSTITUICAO)
}

/// Menor numero de caracteres da justificativa do cancelamento e do motivo da substituicao.
#[uniffi::export]
pub fn justificativa_minimo() -> u32 {
    rustnf::nfse::eventos::MOTIVO_MIN as u32
}

/// Maior numero de caracteres da justificativa do cancelamento e do motivo da substituicao.
#[uniffi::export]
pub fn justificativa_maximo() -> u32 {
    rustnf::nfse::eventos::MOTIVO_MAX as u32
}

/// A justificativa como a Sefin a conta: espacos repetidos e das pontas nao valem.
fn justificativa_normal(texto: &str) -> String {
    texto.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// O faturamento do MEI no ano contra o teto, pelas notas deste aparelho no ambiente configurado.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct LimiteMei {
    pub ano: i32,
    /// Somado das notas que valem, para a tela (`12.345,00`).
    pub faturado: String,
    /// O teto do ano, para a tela (`81.000,00`).
    pub teto: String,
    /// Quanto falta ate o teto, para a tela; `0,00` se ja passou.
    pub falta: String,
    /// O faturado em % do teto, arredondado para baixo.
    pub percentual: u32,
    /// `folga` (abaixo de 80%), `perto` (de 80% ao teto), `acima` (ate 20% acima) ou `muito_acima`.
    pub faixa: String,
    /// A norma do teto, para a tela citar.
    pub fonte: String,
    /// O mensal do ano de abertura, para a tela (`6.750,00`).
    pub mensal_abertura: String,
    /// O mes (1 a 12) em que o MEI abriu neste ano, dito pela pessoa: o teto e' o proporcional. 0 = o do ano inteiro.
    pub abriu_em: u32,
    /// Quantas notas entraram na soma.
    pub notas: u32,
    /// Quantas notas do ano ficaram fora da soma por valor ilegivel (a tela avisa: o faturado esta abaixo do real).
    pub ilegiveis: u32,
}

/// O pacote do mes para o contador, gravado na pasta do app.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct PacoteDoMes {
    /// O `.zip` gravado (XML, eventos e `notas.csv`).
    pub caminho: String,
    /// Quantas notas e quanto somam, em palavras.
    pub resumo: String,
    /// O que ficou fora ou merece atencao (vai tambem no `LEIA-ME.txt` do pacote).
    pub avisos: Vec<String>,
}

/// Centavos como a tela mostra o dinheiro (`1.234,50`; negativo com o sinal na frente, antes `0.-5`).
fn centavos_para_tela(c: i64) -> String {
    let sinal = if c < 0 { "-" } else { "" };
    let a = c.unsigned_abs();
    format!(
        "{sinal}{}",
        valor_para_tela(&format!("{}.{:02}", a / 100, a % 100))
    )
}

fn limite_mei_de(ano: i32, f: &rustnf_app::mei::Faturamento, abriu_em: Option<u32>) -> LimiteMei {
    use rustnf_app::mei::{faixa, teto, teto_do_ano, Faixa};
    let t = teto(ano);
    let vale = teto_do_ano(ano, abriu_em);
    LimiteMei {
        ano,
        faturado: centavos_para_tela(f.total),
        teto: centavos_para_tela(vale),
        falta: centavos_para_tela((vale - f.total).max(0)),
        percentual: u32::try_from(f.total.saturating_mul(100) / vale).unwrap_or(u32::MAX),
        faixa: match faixa(f.total, vale) {
            Faixa::Folga => "folga",
            Faixa::Perto => "perto",
            Faixa::Acima => "acima",
            Faixa::MuitoAcima => "muito_acima",
        }
        .into(),
        fonte: t.fonte.into(),
        mensal_abertura: centavos_para_tela(t.mensal),
        // CALADO-OK: 0 = o mes de abertura nao foi informado, e a tela o pergunta
        abriu_em: abriu_em.unwrap_or(0),
        notas: u32::try_from(f.notas).unwrap_or(u32::MAX),
        ilegiveis: u32::try_from(f.ilegiveis).unwrap_or(u32::MAX),
    }
}

/// Falha que a tela mostra como esta: a mensagem ja vem em portugues e nunca leva senha nem caminho.
#[derive(Debug, uniffi::Error)]
pub enum ErroMotor {
    Falha { mensagem: String },
}

impl std::fmt::Display for ErroMotor {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Falha { mensagem } => f.write_str(mensagem),
        }
    }
}

impl std::error::Error for ErroMotor {}

fn falha(e: impl std::fmt::Display) -> ErroMotor {
    ErroMotor::Falha {
        mensagem: e.to_string(),
    }
}

/// Os dados da empresa (o `[emitente]`) e o ambiente.
#[derive(Debug, Clone, uniffi::Record)]
pub struct Empresa {
    /// CNPJ, sem mascara.
    pub cnpj: String,
    /// Razao social ou nome.
    pub nome: String,
    /// Inscricao municipal; vazio = nao informar.
    pub inscricao_municipal: String,
    /// Codigo IBGE do municipio, 7 digitos.
    pub municipio: String,
    /// 1 nao optante, 2 MEI, 3 ME/EPP.
    pub op_simples: u8,
    /// Regime de apuracao do Simples (`regApTribSN`), 1 a 3: so' ME/EPP, que nao emite sem ele (E0166); 0 = nao escolhido.
    pub regime_apuracao: u8,
    /// Os percentuais aproximados de tributos da nota.
    pub tributos: Tributos,
    /// Aliquota do ISS em percentual (`2,5`); vazio = nao informar. Vai na nota do nao optante e na do ME/EPP com o ISS
    /// retido (`aliquota_iss_vai_na_dps`).
    pub aliquota_iss: String,
    /// `true` = producao (nota com valor fiscal); `false` = producao restrita (teste).
    pub producao: bool,
    /// Serie da DPS (ate 5 digitos); vazio = 1.
    pub serie: String,
    /// O numero da proxima nota nesta serie e neste ambiente. So' anda para a frente.
    pub proximo_numero: u64,
}

/// O total aproximado de tributos (`totTrib`), em percentual com virgula ou ponto; vazio = nao informar. ME/EPP informa
/// `simples` (E0712) e o nao optante um ou mais dos outros (E0713); o MEI nenhum.
#[derive(Debug, Clone, Default, PartialEq, Eq, uniffi::Record)]
pub struct Tributos {
    pub simples: String,
    pub federal: String,
    pub estadual: String,
    pub municipal: String,
}

/// O percentual digitado, com ponto; vazio = `None`. Ate' 2 casas, de 0 a `maximo` (em centesimos de ponto).
fn percentual(texto: &str, o_que: &str, maximo: u32) -> Result<Option<String>, ErroMotor> {
    let t = texto.trim().replace(',', ".");
    if t.is_empty() {
        return Ok(None);
    }
    let (inteira, fracao) = t.split_once('.').unwrap_or((&t, ""));
    let digitos = |s: &str| s.bytes().all(|b| b.is_ascii_digit());
    let centesimos = (digitos(inteira) && digitos(fracao) && fracao.len() <= 2)
        .then(|| format!("{inteira}{fracao:0<2}").parse::<u32>().ok())
        .flatten()
        .filter(|c| !inteira.is_empty() && *c <= maximo)
        .ok_or_else(|| {
            falha(format!(
                "{o_que}: informe um percentual de 0 a {},{:02}, com ate 2 casas",
                maximo / 100,
                maximo % 100
            ))
        })?;
    Ok(Some(format!(
        "{}.{:02}",
        centesimos / 100,
        centesimos % 100
    )))
}

impl Tributos {
    /// O grupo `valores.total` do pedido para o regime `op_simples`; `None` = o MEI, que nao informa.
    fn total(&self, op_simples: u8) -> Result<Option<Value>, ErroMotor> {
        let campos: &[(&str, &str, &str, u32)] = match op_simples {
            3 => &[("percentual_sn", &self.simples, "tributos do Simples", 9_999)],
            1 => &[
                (
                    "percentual_federal",
                    &self.federal,
                    "tributos federais",
                    10_000,
                ),
                (
                    "percentual_estadual",
                    &self.estadual,
                    "tributos estaduais",
                    10_000,
                ),
                (
                    "percentual_municipal",
                    &self.municipal,
                    "tributos municipais",
                    10_000,
                ),
            ],
            _ => return Ok(None),
        };
        let mut total = serde_json::Map::new();
        for (chave, texto, o_que, maximo) in campos {
            if let Some(p) = percentual(texto, o_que, *maximo)? {
                total.insert((*chave).into(), Value::from(p));
            }
        }
        if total.is_empty() {
            return Err(falha(if op_simples == 3 {
                "em Sua empresa, informe o percentual de tributos do Simples Nacional (pergunte ao contador)"
            } else {
                "em Sua empresa, informe o percentual aproximado de tributos: federal, estadual ou municipal (pergunte ao contador)"
            }));
        }
        Ok(Some(Value::Object(total)))
    }
}

fn serie_ou_padrao(serie: &str) -> String {
    let s = serie.trim();
    if s.is_empty() { "1" } else { s }.to_owned()
}

/// O certificado aberto, para a tela. Nunca leva a chave nem a senha.
#[derive(Debug, Clone, uniffi::Record)]
pub struct ResumoCertificado {
    /// Assina hoje.
    pub ok: bool,
    /// Frase pronta para a tela.
    pub frase: String,
    pub avisos: Vec<String>,
    pub titular: String,
    /// CNPJ inteiro ou CPF mascarado.
    pub documento: String,
    /// `AAAA-MM-DD`.
    pub valido_ate: String,
    pub dias_restantes: i64,
}

impl ResumoCertificado {
    fn de(c: &Certificado, cnpj_empresa: Option<&str>) -> Self {
        let r = c.resumo_de_agora(cnpj_empresa);
        Self {
            ok: r.ok,
            frase: r.frase,
            avisos: r.avisos,
            titular: r.titular,
            documento: r.documento,
            valido_ate: r.valido_ate,
            dias_restantes: r.dias_restantes,
        }
    }
}

/// Uma nota mensal no mes de hoje (em Brasilia), para a tela e para o lembrete.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct NotaMensal {
    /// A chave do cadastro.
    pub apelido: String,
    /// CPF ou CNPJ do tomador, sem mascara; vazio = tomador nao identificado.
    pub tomador_documento: String,
    pub tomador_nome: String,
    /// Codigo de tributacao nacional, 6 digitos.
    pub codigo_servico: String,
    pub descricao: String,
    /// Valor com virgula (`150,5`); vazio = a confirmar a cada mes.
    pub valor: String,
    /// O dia cadastrado, de 1 a 31.
    pub dia: u8,
    /// O mes, `AAAA-MM`.
    pub mes: String,
    /// O dia do lembrete neste mes (o proximo dia util, sem sair do mes), `AAAA-MM-DD`.
    pub lembrete: String,
    /// A nota do mes ja foi feita (marcada ou achada nas notas deste aparelho).
    pub feita: bool,
    /// Ja passou do dia do lembrete e a nota nao foi feita.
    pub devida: bool,
    /// O cliente retem o ISS; vazio = a nota mensal e' de antes deste campo, e a tela pergunta.
    pub iss_retido: Option<bool>,
}

fn hoje_em_brasilia() -> chrono::NaiveDate {
    chrono::Utc::now()
        .with_timezone(&rustnf::nfse::base::brasilia())
        .date_naive()
}

fn nota_mensal(d: &rustnf_app::mensal::DoMes, hoje: chrono::NaiveDate) -> NotaMensal {
    let m = &d.mensal;
    NotaMensal {
        apelido: m.apelido.clone(),
        tomador_documento: m.tomador_documento.clone(),
        tomador_nome: m.tomador_nome.clone(),
        codigo_servico: m.ctribnac.clone(),
        descricao: m.descricao.clone(),
        valor: m.valor.replace('.', ","),
        dia: m.dia,
        mes: d.mes.clone(),
        lembrete: d.lembrete.format("%Y-%m-%d").to_string(),
        feita: d.feita,
        devida: d.devida(hoje),
        iss_retido: m.iss_retido,
    }
}

/// O que o formulario de emissao manda: o servico prestado a um tomador.
#[derive(Debug, Clone, uniffi::Record)]
pub struct PedidoServico {
    /// CPF ou CNPJ do tomador, sem mascara; vazio = tomador nao identificado.
    pub tomador_documento: String,
    pub tomador_nome: String,
    /// Codigo de tributacao nacional, 6 digitos.
    pub codigo_servico: String,
    pub descricao: String,
    /// Valor do servico (`150`, `150,50`).
    pub valor: String,
    /// O cliente retem o ISS e o recolhe (`tpRetISSQN` 2). O MEI nao tem retencao (E0583).
    pub iss_retido: bool,
}

/// A nota emitida, para a tela. Rejeicao, falha de rede e nota que nao e' a do pedido chegam como [`ErroMotor`], com o motivo.
#[derive(Debug, Clone, uniffi::Record)]
pub struct Emissao {
    /// O status da Sefin (`autorizada`), ou `nao_conferida`: a nota ja existia e a Sefin nao disse se foi cancelada (o
    /// resumo avisa). A que ja existia cancelada, substituida ou com outros dados chega como [`ErroMotor`].
    pub situacao: String,
    /// Chave de acesso da nota (vazia se nao autorizada).
    pub chave: String,
    /// Numero da NFS-e (vazio se nao autorizada).
    pub numero: String,
    /// Frase pronta: o que aconteceu e o que fazer.
    pub resumo: String,
    /// A resposta inteira em JSON, para quem quiser o detalhe.
    pub json: String,
}

/// Um cliente salvo, para a lista da tela de emissao.
#[derive(Debug, Clone, uniffi::Record)]
pub struct ClienteSalvo {
    /// A chave do cadastro (o nome, ou o nome com o final do documento quando ha dois iguais).
    pub apelido: String,
    /// CPF ou CNPJ, sem mascara.
    pub documento: String,
    pub nome: String,
}

/// Um servico salvo, para a lista da tela de emissao.
#[derive(Debug, Clone, uniffi::Record)]
pub struct ServicoSalvo {
    /// A chave do cadastro (a descricao encurtada).
    pub codigo: String,
    pub descricao: String,
    /// Codigo de tributacao nacional, 6 digitos.
    pub codigo_servico: String,
    /// Valor de costume, com virgula (`150,50`); vazio = sem valor salvo.
    pub valor: String,
}

/// Uma nota da pasta, para a lista de notas emitidas.
#[derive(Debug, Clone, uniffi::Record)]
pub struct NotaEmitida {
    /// Chave de acesso, 50 posicoes.
    pub chave: String,
    /// Numero da NFS-e.
    pub numero: String,
    /// Serie da DPS.
    pub serie: String,
    /// Numero da DPS.
    pub numero_dps: String,
    /// Dia da emissao, `AAAA-MM-DD`.
    pub data: String,
    /// Valor do servico para a tela (`1.234,50`).
    pub valor: String,
    /// `autorizada`, `cancelada`, `substituida` ou `em analise fiscal`.
    pub situacao: String,
    /// CPF ou CNPJ do tomador, sem mascara (vazio = nao identificado).
    pub tomador_documento: String,
    pub tomador_nome: String,
}

/// A nota que ficou sem confirmacao da Sefin: o pedido congelado.
#[derive(Debug, Clone, uniffi::Record)]
pub struct NotaPendente {
    /// Os dados do formulario, como foram enviados.
    pub pedido: PedidoServico,
    pub serie: String,
    /// O numero da DPS, o mesmo em cada reenvio.
    pub numero_dps: u64,
    /// Data e hora de emissao (`dhEmi`), a mesma em cada reenvio.
    pub emissao: String,
    /// O que aconteceu na ultima tentativa.
    pub motivo: String,
}

/// O motor do app: tudo dentro de uma pasta privada.
#[derive(uniffi::Object)]
pub struct Motor {
    pasta: PathBuf,
}

/// Um pedido a Receita por vez (emitir, substituir, reenviar, cancelar) POR PASTA, no processo inteiro: o segundo toque
/// que escape da tela recebe a recusa em vez de virar uma segunda nota ou um segundo evento. Antes a guarda era do
/// `Motor`, e a Activity recriada (girar a tela) criava outro `Motor` com a guarda livre enquanto o pedido do primeiro
/// seguia no ar.
static NA_RECEITA: std::sync::Mutex<std::collections::BTreeSet<PathBuf>> =
    std::sync::Mutex::new(std::collections::BTreeSet::new());

/// A vez do pedido a Receita nesta pasta; solta ao sair do escopo.
struct Vez(PathBuf);

impl Drop for Vez {
    fn drop(&mut self) {
        NA_RECEITA
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .remove(&self.0);
    }
}

impl Motor {
    fn vez(&self) -> Result<Vez, ErroMotor> {
        let livre = NA_RECEITA
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert(self.pasta.clone());
        if !livre {
            return Err(falha(
                "ja ha um pedido sendo enviado a Receita: espere o resultado",
            ));
        }
        Ok(Vez(self.pasta.clone()))
    }

    fn caminho_config(&self) -> PathBuf {
        self.pasta.join(ARQUIVO_CONFIG)
    }

    fn caminho_pfx(&self) -> PathBuf {
        self.pasta.join(ARQUIVO_PFX)
    }

    fn config(&self) -> Result<Config, ErroMotor> {
        let caminho = self.caminho_config();
        if !caminho.exists() {
            return Ok(Config::default());
        }
        Config::ler(&caminho).map_err(falha)
    }

    fn abrir_certificado(&self, senha: String) -> Result<Certificado, ErroMotor> {
        if !self.caminho_pfx().exists() {
            return Err(falha("nenhum certificado importado"));
        }
        rustnf_app::certificado::abrir(&self.caminho_pfx(), &Segredo::novo(senha)).map_err(falha)
    }

    fn runtime() -> Result<tokio::runtime::Runtime, ErroMotor> {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|_| falha("nao foi possivel preparar a conexao"))
    }

    /// Uma pasta de notas por ambiente: os numeros gastos em teste nao empurram a numeracao de producao.
    fn pasta_notas(&self, config: &Config) -> Result<PathBuf, ErroMotor> {
        Ok(self
            .raiz_das_notas(&config.emitente.cnpj)?
            .join(nome_do_ambiente(Self::ambiente(config) == 1)))
    }

    /// As empresas anotadas em [`ARQUIVO_DONO`]; `None` = o arquivo nao existe (so' houve uma empresa neste aparelho). O que nao se
    /// le e' erro: sem ele, as notas de uma empresa iriam para a pasta da outra.
    fn empresas_juntas(&self) -> Result<Option<BTreeSet<String>>, ErroMotor> {
        match std::fs::read_to_string(self.caminho_do_dono()) {
            Ok(t) => Ok(Some(t.split_whitespace().map(str::to_owned).collect())),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(_) => Err(falha(
                "nao foi possivel ler de quem sao as notas deste aparelho; tente de novo",
            )),
        }
    }

    /// `notas/` para as empresas anotadas em [`ARQUIVO_DONO`]; `notas/<CNPJ>/` para as outras.
    fn raiz_das_notas(&self, cnpj: &str) -> Result<PathBuf, ErroMotor> {
        let pasta = self.pasta.join(PASTA_NOTAS);
        Ok(match self.empresas_juntas()? {
            Some(juntas) if !cnpj.is_empty() && !juntas.contains(cnpj) => pasta.join(cnpj),
            _ => pasta,
        })
    }

    /// O arquivo leva o CNPJ no nome: a abertura e' da empresa, e o app pode trocar de empresa.
    fn caminho_da_abertura(&self, config: &Config) -> PathBuf {
        let cnpj: String = (config.emitente.cnpj.chars())
            .filter(char::is_ascii_alphanumeric)
            .collect();
        self.pasta.join(format!("mei_abertura-{cnpj}.txt"))
    }

    fn abertura_do_mei(&self, config: &Config, ano: i32) -> Option<u32> {
        // CALADO-OK: sem o arquivo (ou com ele estragado) vale o teto do ano, e o cartao segue perguntando
        let texto = std::fs::read_to_string(self.caminho_da_abertura(config)).ok()?;
        let (a, m) = texto.trim().split_once('-')?;
        (a.parse() == Ok(ano))
            .then(|| m.parse().ok())
            .flatten()
            .filter(|m| (1..=12).contains(m))
    }

    fn caminho_do_dono(&self) -> PathBuf {
        self.pasta.join(PASTA_NOTAS).join(ARQUIVO_DONO)
    }

    /// Quem emitiu as notas da pasta de `config`, nos dois ambientes.
    fn quem_emitiu(&self, config: &Config) -> Result<QuemEmitiu, ErroMotor> {
        let mut quem = QuemEmitiu::default();
        for producao in [true, false] {
            let pasta = self
                .raiz_das_notas(&config.emitente.cnpj)?
                .join(nome_do_ambiente(producao));
            if !existe(&pasta)? {
                continue;
            }
            quem.pendente |= existe(&pasta.join(ARQUIVO_PENDENTE))?;
            match ler_notas(pasta).and_then(|n| n.listar()) {
                // a chave da NFS-e: municipio (7), ambiente (1), tipo de inscricao (1; 2 = CNPJ), inscricao (14)
                Ok(notas) => quem.cnpjs.extend(
                    (notas.iter())
                        .filter(|r| r.chave.get(8..9) == Some("2"))
                        .filter_map(|r| r.chave.get(9..23).map(str::to_uppercase)),
                ),
                // estragada, a lista nao volta a se ler sozinha, e a pessoa nao pode ficar presa a' empresa de antes
                Err(ErroNotas::Corrompido | ErroNotas::MaisNovo) => quem.ilegivel = true,
                // o que falhou so' agora nao decide de quem e' a pasta: as duas empresas ficariam juntas para sempre
                Err(_) => {
                    return Err(falha(
                        "nao foi possivel ler agora as notas da empresa de antes, e nada mudou; tente de novo",
                    ))
                }
            }
        }
        Ok(quem)
    }

    /// Onde ficam as notas de `cnpj` quando ele entra no lugar da empresa de `antes`. So' quem entra no lugar de uma empresa que
    /// ja emitiu ganha a pasta dele: juntas, a lista, o limite do MEI e o pacote do contador de uma levavam as notas da outra.
    /// Sem nota da de antes, e' o CNPJ que se corrige, e a numeracao informada continua. Quem ja tinha notas de duas empresas
    /// na mesma pasta (ate' a 0.62.3) segue vendo as duas.
    fn lugar_das_notas(&self, antes: &Config, cnpj: &str) -> Result<Lugar, ErroMotor> {
        let de_antes = &antes.emitente.cnpj;
        let anotados = self.empresas_juntas()?;
        let quem = self.quem_emitiu(antes)?;
        let emitiu = quem.pendente || quem.cnpjs.contains(de_antes);
        let ja_tem = existe(&self.pasta.join(PASTA_NOTAS).join(cnpj))?;
        let juntas = anotados.as_ref().is_none_or(|d| d.contains(de_antes));
        let mut donos = anotados.unwrap_or(quem.cnpjs);
        if juntas {
            donos.insert(de_antes.clone());
            // a lista que nao se le nao diz de quem sao as notas: fica como sempre foi, tudo a vista
            if (!emitiu || quem.ilegivel) && !ja_tem {
                donos.insert(cnpj.to_owned());
            }
        }
        Ok(Lugar {
            herda: !juntas && !emitiu && !quem.ilegivel && !ja_tem && !donos.contains(cnpj),
            donos,
        })
    }

    /// Grava o que [`Self::lugar_das_notas`] decidiu, antes de a empresa trocar.
    fn trocar_de_empresa(&self, antes: &Config, cnpj: &str) -> Result<(), ErroMotor> {
        let lugar = self.lugar_das_notas(antes, cnpj)?;
        let pasta = self.pasta.join(PASTA_NOTAS);
        let nao_criou = |_| falha("nao foi possivel criar a pasta do app");
        std::fs::create_dir_all(&pasta).map_err(nao_criou)?;
        if lugar.herda {
            // a pasta nova so' aparece com a numeracao dos dois ambientes: pela metade, a proxima tentativa a daria por pronta
            let de = self.raiz_das_notas(&antes.emitente.cnpj)?;
            let montando = pasta.join(format!("{cnpj}.novo"));
            if existe(&montando)? {
                std::fs::remove_dir_all(&montando).map_err(nao_criou)?;
            }
            for producao in [true, false] {
                let numeracao = Path::new(nome_do_ambiente(producao)).join(ARQUIVO_NUMERACAO);
                let bytes = match std::fs::read(de.join(&numeracao)) {
                    Ok(b) => b,
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
                    Err(_) => return Err(falha("nao foi possivel ler a numeracao das notas")),
                };
                std::fs::create_dir_all(montando.join(nome_do_ambiente(producao)))
                    .map_err(nao_criou)?;
                escrever_atomico(&montando.join(&numeracao), &bytes, "a numeracao das notas")?;
            }
            if existe(&montando)? {
                std::fs::rename(&montando, pasta.join(cnpj)).map_err(nao_criou)?;
            }
        }
        let donos = lugar.donos.into_iter().collect::<Vec<_>>().join("\n");
        escrever_atomico(
            &self.caminho_do_dono(),
            donos.as_bytes(),
            "a troca de empresa",
        )
    }

    fn notas(&self, config: &Config) -> Result<Notas, ErroMotor> {
        abrir_notas(self.pasta_notas(config)?)
    }

    /// Os cadastros ficam na raiz do app, fora da pasta de notas de cada ambiente: o cliente salvo no teste segue
    /// valendo na producao.
    fn cadastros(&self) -> Result<Cadastros, ErroMotor> {
        std::fs::create_dir_all(&self.pasta)
            .map_err(|_| falha("nao foi possivel criar a pasta do app"))?;
        Cadastros::abrir(&self.pasta).map_err(falha)
    }

    fn ambiente(config: &Config) -> u8 {
        if config.sefin.ambiente == "producao" {
            1
        } else {
            2
        }
    }

    fn config_para_emitir(&self) -> Result<Config, ErroMotor> {
        let config = self.config()?;
        if config.emitente.cnpj.is_empty() && config.emitente.cpf.is_empty() {
            return Err(falha("preencha os dados da empresa antes de emitir"));
        }
        Ok(config)
    }

    fn emissor(&self, senha: String, config: &Config) -> Result<Arc<dyn Emissor>, ErroMotor> {
        rustnf_app::certificado::emissor(
            &self.caminho_pfx(),
            &Segredo::novo(senha),
            Self::ambiente(config),
            config.sefin.algoritmo(),
            Duration::from_secs(config.sefin.tempo_limite_s),
            &config.sefin.leiaute,
            config.sefin.folga_relogio_s,
            &Enderecos::da_config(&config.sefin).map_err(falha)?,
            Some(&self.pasta_notas(config)?),
        )
        .map_err(falha)
    }

    fn caminho_pendente(&self, config: &Config) -> Result<PathBuf, ErroMotor> {
        Ok(self.pasta_notas(config)?.join(ARQUIVO_PENDENTE))
    }

    /// O pedido congelado, o formulario e o motivo; `None` sem nota pendente.
    fn ler_pendente(
        &self,
        config: &Config,
    ) -> Result<Option<(Value, PedidoServico, String)>, ErroMotor> {
        let texto = match std::fs::read_to_string(self.caminho_pendente(config)?) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(_) => return Err(falha("nao foi possivel ler a nota pendente")),
        };
        let ilegivel =
            || falha("a nota pendente esta ilegivel: desista dela e confira as notas na Sefin");
        let v: Value = serde_json::from_str(&texto).map_err(|_| ilegivel())?;
        let congelado = v
            .get("pedido")
            .filter(|p| p.is_object())
            .ok_or_else(ilegivel)?;
        let campo = |nome: &str| {
            v["formulario"][nome]
                .as_str()
                .map(str::to_owned)
                .ok_or_else(ilegivel)
        };
        let pedido = PedidoServico {
            tomador_documento: campo("tomador_documento")?,
            tomador_nome: campo("tomador_nome")?,
            codigo_servico: campo("codigo_servico")?,
            descricao: campo("descricao")?,
            valor: campo("valor")?,
            // do pedido congelado, que e' o que vai a Sefin
            iss_retido: congelado["valores"]["municipal"]["retencao"] == 2,
        };
        let motivo = v["motivo"].as_str().unwrap_or_default().to_owned();
        Ok(Some((congelado.clone(), pedido, motivo)))
    }

    fn gravar_pendente(
        &self,
        config: &Config,
        congelado: &Value,
        pedido: &PedidoServico,
        motivo: &str,
    ) -> Result<(), ErroMotor> {
        let v = serde_json::json!({
            "versao": 1,
            "pedido": congelado,
            "formulario": {
                "tomador_documento": pedido.tomador_documento,
                "tomador_nome": pedido.tomador_nome,
                "codigo_servico": pedido.codigo_servico,
                "descricao": pedido.descricao,
                "valor": pedido.valor,
            },
            "motivo": motivo,
        });
        let texto = serde_json::to_string_pretty(&v).unwrap_or_default();
        escrever_atomico(
            &self.caminho_pendente(config)?,
            texto.as_bytes(),
            "a nota pendente",
        )
    }

    fn apagar_pendente(&self, config: &Config) -> Result<(), ErroMotor> {
        match std::fs::remove_file(self.caminho_pendente(config)?) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(_) => Err(falha("nao foi possivel apagar a nota pendente")),
        }
    }

    fn recusar_se_pendente(&self, config: &Config) -> Result<(), ErroMotor> {
        if self.ler_pendente(config)?.is_some() {
            return Err(falha(
                "ha uma nota sem confirmacao da Sefin: tente de novo ou desista dela antes de emitir outra",
            ));
        }
        Ok(())
    }

    /// Congela o pedido (proximo numero da serie, `dhEmi` de agora com a folga do relogio) e envia.
    fn emitir_com(
        &self,
        emissor: &dyn Emissor,
        config: &Config,
        pedido: &PedidoServico,
    ) -> Result<Emissao, ErroMotor> {
        self.emitir_substituindo(emissor, config, pedido, None, None)
    }

    /// Como [`Self::emitir_com`]; com `substituicao`, a DPS leva o grupo `subst` e substitui a nota dele, com a
    /// `competencia` da nota substituida (a Sefin nao deixa muda-la: E0061).
    fn emitir_substituindo(
        &self,
        emissor: &dyn Emissor,
        config: &Config,
        pedido: &PedidoServico,
        substituicao: Option<Value>,
        competencia: Option<String>,
    ) -> Result<Emissao, ErroMotor> {
        let notas = self.notas(config)?;
        let serie = serie_ou_padrao(&config.emitente.serie);
        let numero = notas.proximo_numero(&serie).map_err(falha)?;
        let mut congelado = self.montar(config, pedido)?;
        congelado["serie"] = Value::from(serie);
        congelado["numero"] = Value::from(numero);
        let competencia = competencia.filter(|c| !c.trim().is_empty());
        let emissao = rustnf_app::nucleo::dh_emi(
            chrono::Utc::now(),
            config.sefin.folga_relogio_s,
            rustnf::nfse::base::fuso_do_municipio(&config.emitente.municipio),
            competencia.as_deref(),
        );
        // a competencia e' o dia do dhEmi (o do municipio da empresa), nao o do relogio do aparelho: noutro fuso, perto da meia-noite,
        // o dia local passaria do da emissao e a Sefin recusaria (E0015)
        congelado["competencia"] = Value::from(emissao.chars().take(10).collect::<String>());
        congelado["emissao"] = Value::from(emissao);
        if let Some(s) = substituicao {
            congelado["substituicao"] = s;
        }
        if let Some(c) = competencia {
            congelado["competencia"] = Value::from(c.trim().chars().take(10).collect::<String>());
        }
        self.enviar(emissor, config, &notas, congelado, pedido)
    }

    /// O pedido da DPS com o que o regime da empresa exige. A falta (regime de apuracao, percentual de tributos, aliquota
    /// do ISS retido) para aqui com o que fazer, em vez de voltar como rejeicao da Sefin.
    fn montar(&self, config: &Config, pedido: &PedidoServico) -> Result<Value, ErroMotor> {
        let e = &config.emitente;
        exigir_apuracao(e.op_simples, e.regime_apuracao)?;
        if pedido.iss_retido {
            if e.op_simples == 2 {
                return Err(falha(
                    "MEI nao tem ISS retido (regra E0583 da Sefin): desmarque a retencao",
                ));
            }
            if so_alfanumericos(&pedido.tomador_documento).is_empty() {
                return Err(falha(
                    "para o cliente reter o ISS, informe o CPF ou o CNPJ dele",
                ));
            }
            if e.op_simples == 3 && e.regime_apuracao == 1 && e.aliquota_iss.is_empty() {
                return Err(falha(
                    "com o ISS retido, a nota do Simples Nacional leva a aliquota do ISS: informe-a em Sua empresa (pergunte ao contador)",
                ));
            }
        }
        let mut montado = montar_pedido(pedido);
        if let Some(total) = self.tributos()?.total(e.op_simples)? {
            montado["valores"]["total"] = total;
        }
        // o reenvio e' a MESMA nota: o que se mudar depois em Sua empresa nao entra nela
        rustnf_app::config::aplicar_emitente(&mut montado, e);
        Ok(montado)
    }

    /// Os percentuais guardados; sem arquivo, vazios.
    fn tributos(&self) -> Result<Tributos, ErroMotor> {
        let texto = match std::fs::read_to_string(self.pasta.join(ARQUIVO_TRIBUTOS)) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Tributos::default()),
            Err(_) => return Err(falha("nao foi possivel ler os percentuais de tributos")),
        };
        let v: Value = serde_json::from_str(&texto).map_err(|_| {
            falha("os percentuais de tributos estao ilegiveis: preencha-os de novo em Sua empresa")
        })?;
        // CALADO-OK: percentual que falta no arquivo aparece vazio na tela e em `falta_na_empresa`
        let campo = |nome: &str| v[nome].as_str().unwrap_or_default().to_owned();
        Ok(Tributos {
            simples: campo("simples"),
            federal: campo("federal"),
            estadual: campo("estadual"),
            municipal: campo("municipal"),
        })
    }

    fn gravar_tributos(&self, t: &Tributos) -> Result<(), ErroMotor> {
        let v = serde_json::json!({
            "simples": t.simples.trim(),
            "federal": t.federal.trim(),
            "estadual": t.estadual.trim(),
            "municipal": t.municipal.trim(),
        });
        escrever_atomico(
            &self.pasta.join(ARQUIVO_TRIBUTOS),
            v.to_string().as_bytes(),
            "os percentuais de tributos",
        )
    }

    /// A nota deste aparelho que ainda vale (autorizada): so' ela se cancela ou se substitui.
    fn nota_que_vale(&self, notas: &Notas, chave: &str) -> Result<Registro, ErroMotor> {
        let registro = notas
            .listar()
            .map_err(falha)?
            .into_iter()
            .find(|r| r.chave == chave)
            .ok_or_else(|| falha("nota nao encontrada neste aparelho"))?;
        if registro.situacao != Situacao::Autorizada {
            return Err(falha(format!(
                "esta nota ja esta {}: so' a nota autorizada pode ser cancelada ou substituida",
                registro.situacao.texto()
            )));
        }
        Ok(registro)
    }

    fn substituir_com(
        &self,
        emissor: &dyn Emissor,
        config: &Config,
        chave: &str,
        motivo: &str,
        texto: &str,
        pedido: &PedidoServico,
    ) -> Result<Emissao, ErroMotor> {
        self.recusar_se_pendente(config)?;
        let notas = self.notas(config)?;
        self.nota_que_vale(&notas, chave)?;
        let original = rustnf::nfse::leitura::ler_nfse(&notas.ler_xml(chave).map_err(falha)?)
            .map_err(falha)?;
        // E0061 da Sefin: nota original de MEI nao muda o valor nem o tomador identificado na substituta
        if config.emitente.op_simples == 2 {
            let doc = |s: &str| -> String {
                s.chars()
                    .filter(char::is_ascii_alphanumeric)
                    .collect::<String>()
                    .to_uppercase()
            };
            let mesmo_valor = rustnf_app::mei::centavos_do_texto(&original.valor_servico)
                == rustnf_app::mei::centavos_do_texto(&pedido.valor.replace(',', "."));
            let mesmo_tomador = doc(&original.tomador_documento).is_empty()
                || doc(&original.tomador_documento) == doc(&pedido.tomador_documento);
            if !mesmo_valor || !mesmo_tomador {
                return Err(falha(
                    "MEI: a nota que substitui nao pode mudar o valor do servico nem o cliente identificado \
                     (regra E0061 da Sefin). Para corrigir o valor ou o cliente, cancele esta nota e emita outra.",
                ));
            }
        }
        let texto = justificativa_normal(texto);
        let substituicao = serde_json::json!({
            "chave": chave,
            "motivo": motivo.trim(),
            "texto": texto,
        });
        self.emitir_substituindo(
            emissor,
            config,
            pedido,
            Some(substituicao),
            Some(original.competencia),
        )
    }

    fn cancelar_com(
        &self,
        emissor: &dyn Emissor,
        config: &Config,
        chave: &str,
        motivo: &str,
        justificativa: &str,
    ) -> Result<String, ErroMotor> {
        let notas = self.notas(config)?;
        self.nota_que_vale(&notas, chave)?;
        let c = Self::runtime()?.block_on(rustnf_app::pedido::cancelar_pedido_completo(
            emissor,
            chave,
            motivo.trim(),
            &justificativa_normal(justificativa),
            Some(&notas),
        ));
        let r = &c.resultado;
        if r.ok() {
            let mut frase = r.frase.clone();
            if c.marcada == Some(false) {
                frase.push_str(
                    "\nA lista deste aparelho nao foi atualizada: use Conferir o cancelamento.",
                );
            }
            return Ok(frase);
        }
        let texto = texto_da_falha(r);
        if sem_resposta(r) || c.sem_conferir {
            return Err(falha(format!("{texto}\n\n{AVISO_CANCELAMENTO}")));
        }
        Err(falha(texto))
    }

    fn conferir_cancelamento_com(
        &self,
        emissor: &dyn Emissor,
        config: &Config,
        chave: &str,
    ) -> Result<bool, ErroMotor> {
        let notas = self.notas(config)?;
        let r = Self::runtime()?.block_on(emissor.cancelada(chave));
        match r.status {
            Status::Ok => {
                // o evento achado pode ser o da substituicao (105102): a nota sai da lista das que valem do mesmo jeito
                let situacao = match rustnf::nfse::leitura::ler_evento(&r.xml_retorno) {
                    Ok(e) if e.tipo == rustnf::nfse::eventos::SUBSTITUICAO => Situacao::Substituida,
                    _ => Situacao::Cancelada,
                };
                if situacao == Situacao::Cancelada {
                    notas
                        .marcar_cancelada_com_evento(chave, &r.xml_retorno)
                        .map_err(falha)?;
                } else {
                    notas.definir_situacao(chave, situacao).map_err(falha)?;
                }
                Ok(true)
            }
            Status::NaoEncontrada => Ok(false),
            _ => Err(falha(texto_da_falha(&r))),
        }
    }

    fn reenviar_com(&self, emissor: &dyn Emissor, config: &Config) -> Result<Emissao, ErroMotor> {
        let (congelado, pedido, _) = self
            .ler_pendente(config)?
            .ok_or_else(|| falha("nao ha nota pendente"))?;
        let notas = self.notas(config)?;
        let mut config = config.clone();
        if congelado["prestador"].is_object() {
            // o pedido ja leva o emitente do primeiro envio: o que estava vazio nele continua vazio
            config.emitente = Emitente {
                cnpj: config.emitente.cnpj,
                cpf: config.emitente.cpf,
                op_simples: config.emitente.op_simples,
                ..Emitente::default()
            };
        }
        self.enviar(emissor, &config, &notas, congelado, &pedido)
    }

    /// As notas mensais no mes de `hoje`, procurando a nota do mes nas notas do ambiente configurado.
    fn mensais_em(&self, hoje: chrono::NaiveDate) -> Result<Vec<NotaMensal>, ErroMotor> {
        let lista = self.cadastros()?.mensais().listar("").map_err(falha)?;
        let config = self.config()?;
        // pasta de notas que ainda nao existe = nenhuma nota: so' a marca vale. A que nao se le e' erro: a nota do mes ja' emitida
        // apareceria como devida
        let pasta = self.pasta_notas(&config)?;
        let notas = if existe(&pasta)? {
            Some(abrir_notas(pasta)?)
        } else {
            None
        };
        let do_mes =
            rustnf_app::mensal::do_mes(lista, notas.as_ref(), Self::ambiente(&config) != 1, hoje)
                .map_err(falha)?;
        Ok(do_mes.iter().map(|d| nota_mensal(d, hoje)).collect())
    }

    fn marcar_mensal_em(
        &self,
        apelido: &str,
        chave: &str,
        hoje: chrono::NaiveDate,
    ) -> Result<(), ErroMotor> {
        let em_teste = Self::ambiente(&self.config()?) != 1;
        // ler e gravar dentro da trava da pasta: um salvar no meio (desta ou de outra copia do motor) perderia a marca
        self.cadastros()?
            .mensais()
            .gravar_pela_lista(|lista| {
                let mut m = Conjunto::achar(lista, apelido)
                    .cloned()
                    .ok_or_else(mensal_nao_encontrada)?;
                rustnf_app::mensal::marcar(
                    &mut m,
                    &rustnf_app::mensal::mes_de(hoje),
                    chave,
                    em_teste,
                );
                let apelido = m.apelido.clone();
                Ok((m, Some(apelido)))
            })
            .map(|_| ())
            .map_err(falha)
    }

    /// Envia o pedido congelado. Sem resposta da Sefin: grava (ou mantem) a pendente. Autorizada ou rejeitada: a
    /// pendente sai (a rejeitada nao gasta o numero). Recusa antes de enviar: nada muda.
    fn enviar(
        &self,
        emissor: &dyn Emissor,
        config: &Config,
        notas: &Notas,
        congelado: Value,
        pedido: &PedidoServico,
    ) -> Result<Emissao, ErroMotor> {
        // guardada ANTES do envio: o aparelho pode encerrar o app com a nota no ar (ou ficar sem espaco), e sem isto ninguem
        // saberia que ela pode ter saido, nem com que numero. Se nao grava, nada se envia
        let ja_pendente = self.ler_pendente(config)?.is_some();
        if !ja_pendente {
            self.gravar_pendente(config, &congelado, pedido, MOTIVO_INTERROMPIDO)
                .map_err(|e| {
                    falha(format!(
                        "Nada foi enviado: {e}. Confira o espaco livre do aparelho."
                    ))
                })?;
        }
        // o que nem saiu nao fica como pendente (a de um envio anterior fica: ela PODE ter saido)
        let nada_saiu = || {
            if ja_pendente {
                Ok(())
            } else {
                self.apagar_pendente(config)
            }
        };
        let antes = anotacao_da_dps(notas, &congelado, emissor.ambiente());
        let emitida = Self::runtime()?
            .block_on(rustnf_app::pedido::emitir_pedido_completo(
                emissor,
                congelado.clone(),
                &config.emitente,
                config.sefin.folga_relogio_s,
                Some(notas),
            ))
            .map_err(|e| {
                // CALADO-OK: a pendente que nao se apagou aparece na tela, e "Tentar de novo" nao duplica
                let _ = nada_saiu();
                falha(e)
            })?;
        let r = &emitida.resultado;
        let mut avisos = Vec::new();
        // a substituta autorizada tira a substituida da lista das que valem (a Sefin registra o 105102 sozinha). A que ja
        // existia e difere do pedido so' conta se for mesmo a substituta (ja' cancelada): o XML dela diz qual substituiu
        if r.status == Status::Autorizada {
            if let Some(substituida) = congelado["substituicao"]["chave"]
                .as_str()
                .filter(|c| emitida.diferencas.is_empty() || r.xml_retorno.contains(c))
            {
                if notas
                    .definir_situacao(substituida, Situacao::Substituida)
                    .is_err()
                {
                    avisos.push(
                        "a nota substituida nao foi marcada como substituida neste aparelho: nao a cancele nem a substitua de novo",
                    );
                }
            }
        }
        match r.status {
            Status::Autorizada => {
                // a nota ja' saiu: nao apagar o pendente vira aviso, nunca erro (a tela diria que nao emitiu)
                if self.apagar_pendente(config).is_err() {
                    avisos.push("o pedido pendente nao foi apagado deste aparelho: toque em 'Desistir desta nota' no aviso de pendente (a nota ja foi emitida)");
                }
            }
            Status::Rejeitada => {
                // o motivo da rejeicao e' o que a pessoa precisa ler: nao apagar vira aviso
                if self.apagar_pendente(config).is_err() {
                    avisos.push("o pedido pendente nao foi apagado deste aparelho: toque em 'Desistir desta nota' no aviso de pendente (a Receita recusou esta nota)");
                }
            }
            // a conexao nem abriu: nada saiu do aparelho, e dizer que a nota PODE ter sido emitida seria mentira. A de um
            // envio anterior segue pendente
            _ if !ja_pendente && r.http == 0 && r.detalhe == CONEXAO_NAO_ABRIU => {
                // CALADO-OK: a pendente que nao se apagou aparece na tela, e tentar de novo nao duplica: nada saiu
                let _ = self.apagar_pendente(config);
                // sem saber o que havia antes, a anotacao fica
                if let Ok(antes) = &antes {
                    let ambiente = emissor.ambiente();
                    // CALADO-OK: a anotacao que sobra so' faz o pacote do mes avisar de uma nota a conferir
                    let _ = esquecer_a_que_nao_saiu(notas, &congelado, ambiente, antes.as_ref());
                }
                return Err(falha(AVISO_NADA_SAIU));
            }
            _ if sem_resposta(r) => {
                // CALADO-OK: a pendente ja' esta gravada desde antes do envio; aqui so' muda o motivo que ela mostra
                let _ = self.gravar_pendente(config, &congelado, pedido, &r.frase);
                if r.http == 0 {
                    // o `FalhaRede::Tls` da biblioteca: a internet esta boa, e quem recusa e' a conexao segura
                    let tls = r.detalhe.starts_with("TLS:");
                    return Err(falha(if tls {
                        AVISO_CONEXAO_SEGURA
                    } else {
                        AVISO_SEM_CONEXAO
                    }));
                }
                let texto = emissao_de(&emitida)
                    .err()
                    .map(|e| e.to_string())
                    .unwrap_or_default();
                return Err(falha(format!("{texto}\n\n{AVISO_PENDENTE}")));
            }
            _ => {
                // CALADO-OK: a pendente que nao se apagou aparece na tela; o que a pessoa precisa ler e' o motivo da recusa
                let _ = nada_saiu();
            }
        }
        let com_avisos = |texto: String| avisos.iter().fold(texto, |t, a| format!("{t}\n{a}"));
        match emissao_de(&emitida) {
            Ok(mut e) => {
                e.resumo = com_avisos(e.resumo);
                Ok(e)
            }
            Err(e) => Err(falha(com_avisos(e.to_string()))),
        }
    }
}

fn documento_da_empresa(config: &Config) -> Option<&str> {
    let e = &config.emitente;
    let d = if e.cnpj.is_empty() { &e.cpf } else { &e.cnpj };
    (!d.is_empty()).then_some(d.as_str())
}

/// Grava pela gravacao atomica da camada de aplicacao: temporario de nome unico, ida ao disco antes de trocar de nome.
/// Uma queda de energia no meio deixa o arquivo antigo inteiro, nunca vazio (o pedido pendente, o certificado).
fn nome_do_ambiente(producao: bool) -> &'static str {
    if producao {
        "producao"
    } else {
        "restrita"
    }
}

/// Quem emitiu as notas de uma pasta.
#[derive(Default)]
struct QuemEmitiu {
    cnpjs: BTreeSet<String>,
    /// Ha uma nota sem confirmacao: ela pode ter saido.
    pendente: bool,
    /// Uma das listas nao se le.
    ilegivel: bool,
}

/// O que muda nas pastas quando uma empresa entra no lugar de outra.
struct Lugar {
    /// As empresas de `notas/`.
    donos: BTreeSet<String>,
    /// A pasta nova comeca com a numeracao da empresa de antes, que nada emitiu.
    herda: bool,
}

/// Existe? O que nao responde e' erro, e nunca "nao existe".
fn existe(caminho: &Path) -> Result<bool, ErroMotor> {
    caminho
        .try_exists()
        .map_err(|_| falha("nao foi possivel ler a pasta do app; tente de novo"))
}

/// No aparelho nao ha linha de comando para refazer a lista que sumiu: ela se refaz aqui, dos XML guardados.
fn ler_notas(pasta: PathBuf) -> Result<Notas, ErroNotas> {
    let notas = Notas::abrir(pasta)?;
    if matches!(notas.listar(), Err(ErroNotas::IndiceSumiu)) {
        notas.reindexar()?;
    }
    Ok(notas)
}

fn abrir_notas(pasta: PathBuf) -> Result<Notas, ErroMotor> {
    ler_notas(pasta).map_err(falha)
}

/// A anotacao da DPS de `congelado` (serie, numero e ambiente), se ha' uma.
fn anotacao_da_dps(
    notas: &Notas,
    congelado: &Value,
    ambiente: u8,
) -> Result<Option<SemResposta>, ErroNotas> {
    let numero = match &congelado["numero"] {
        Value::String(n) => n.trim().parse().ok(),
        n => n.as_u64(),
    };
    let (Some(serie), Some(numero)) = (congelado["serie"].as_str(), numero) else {
        return Ok(None);
    };
    notas.a_mesma_sem_resposta(&SemResposta {
        serie: serie.to_string(),
        numero,
        ambiente,
        ..SemResposta::default()
    })
}

/// A conexao nem abriu: a DPS anotada antes do envio nao conta como nota que pode existir. A que ja' tinha saido `antes` com o mesmo
/// numero (a pessoa desistiu dela) volta como era, com o cliente e o valor dela.
fn esquecer_a_que_nao_saiu(
    notas: &Notas,
    congelado: &Value,
    ambiente: u8,
    antes: Option<&SemResposta>,
) -> Result<(), ErroNotas> {
    match anotacao_da_dps(notas, congelado, ambiente)? {
        Some(s) => notas.esquecer_sem_resposta(&s, antes),
        None => Ok(()),
    }
}

fn so_alfanumericos(texto: &str) -> String {
    texto.chars().filter(char::is_ascii_alphanumeric).collect()
}

/// ME/EPP sem o regime de apuracao: a Sefin rejeita toda nota (E0166).
fn exigir_apuracao(op_simples: u8, regime_apuracao: u8) -> Result<(), ErroMotor> {
    if op_simples == 3 && regime_apuracao == 0 {
        return Err(falha(
            "em Sua empresa, escolha como o Simples Nacional apura os tributos (pergunte ao contador)",
        ));
    }
    Ok(())
}

fn escrever_atomico(destino: &Path, bytes: &[u8], o_que: &str) -> Result<(), ErroMotor> {
    rustnf_app::atomico::gravar(destino, bytes)
        .map_err(|_| falha(format!("nao foi possivel gravar {o_que}")))
}

#[uniffi::export]
impl Motor {
    /// O motor sobre a pasta privada do app (no Android, `Context.filesDir`).
    #[uniffi::constructor]
    pub fn novo(pasta: String) -> Arc<Self> {
        Arc::new(Self {
            pasta: PathBuf::from(pasta),
        })
    }

    /// A empresa configurada; sem configuracao, tudo vazio, MEI e producao restrita.
    pub fn empresa(&self) -> Result<Empresa, ErroMotor> {
        let c = self.config()?;
        let novo = !self.caminho_config().exists();
        Ok(Empresa {
            cnpj: c.emitente.cnpj.clone(),
            nome: c.emitente.nome.clone(),
            inscricao_municipal: c.emitente.inscricao_municipal.clone(),
            municipio: c.emitente.municipio.clone(),
            op_simples: if novo { 2 } else { c.emitente.op_simples },
            regime_apuracao: c.emitente.regime_apuracao,
            // CALADO-OK: ilegivel, a tela abre com os percentuais vazios para preencher; `falta_na_empresa` diz o motivo
            tributos: self.tributos().unwrap_or_default(),
            aliquota_iss: c.emitente.aliquota_iss.replace('.', ","),
            producao: Self::ambiente(&c) == 1,
            serie: serie_ou_padrao(&c.emitente.serie),
            proximo_numero: self
                .notas(&c)?
                .proximo_numero(&serie_ou_padrao(&c.emitente.serie))
                .map_err(falha)?,
        })
    }

    /// O que ainda falta em Sua empresa para emitir, em palavras; `None` = nada.
    pub fn falta_na_empresa(&self) -> Result<Option<String>, ErroMotor> {
        let e = self.config()?.emitente;
        if e.cnpj.is_empty() && e.cpf.is_empty() {
            return Ok(Some("preencha os dados da empresa".into()));
        }
        let falta = exigir_apuracao(e.op_simples, e.regime_apuracao)
            .and_then(|()| self.tributos()?.total(e.op_simples).map(|_| ()));
        Ok(falta.err().map(|f| f.to_string()))
    }

    /// O numero da proxima nota da `serie` no ambiente pedido, para a tela ao trocar a empresa, o ambiente ou a serie: cada um
    /// tem a sua numeracao, e o numero do teste gravado na producao nao volta. `cnpj` vazio e' a empresa configurada.
    pub fn proximo_numero_em(
        &self,
        cnpj: String,
        producao: bool,
        serie: String,
    ) -> Result<u64, ErroMotor> {
        let mut c = self.config()?;
        c.sefin.ambiente = nome_do_ambiente(producao).into();
        let serie = serie_ou_padrao(&serie);
        let cnpj = cnpj.trim().to_uppercase();
        let de_antes = &c.emitente.cnpj;
        let pasta = if cnpj.is_empty() || de_antes.is_empty() || cnpj == *de_antes {
            self.pasta_notas(&c)?
        } else {
            let lugar = self.lugar_das_notas(&c, &cnpj)?;
            let raiz = if lugar.herda {
                self.raiz_das_notas(de_antes)?
            } else if lugar.donos.contains(&cnpj) {
                self.pasta.join(PASTA_NOTAS)
            } else {
                self.pasta.join(PASTA_NOTAS).join(&cnpj)
            };
            let pasta = raiz.join(nome_do_ambiente(producao));
            if !existe(&pasta)? {
                // nada emitido la' ainda; so' perguntar nao cria a pasta
                return Ok(1);
            }
            pasta
        };
        abrir_notas(pasta)?.proximo_numero(&serie).map_err(falha)
    }

    /// Grava a empresa, conferindo os campos antes.
    pub fn salvar_empresa(&self, empresa: Empresa) -> Result<(), ErroMotor> {
        // a numeracao e o ambiente nao mudam no meio de um pedido a Receita (a nota no ar usa os de antes)
        let _vez = self.vez()?;
        let mut c = self.config()?;
        // o regime de apuracao so' existe no ME/EPP (E0162), e o MEI nao informa a aliquota (E0600)
        let regime_apuracao = if empresa.op_simples == 3 {
            empresa.regime_apuracao
        } else {
            0
        };
        exigir_apuracao(empresa.op_simples, regime_apuracao)?;
        empresa.tributos.total(empresa.op_simples)?;
        let aliquota_iss = if empresa.op_simples == 2 {
            String::new()
        } else {
            // CALADO-OK: campo vazio = nao informar a aliquota; o ISS retido que precisa dela para em `montar`
            percentual(&empresa.aliquota_iss, "aliquota do ISS", 500)?.unwrap_or_default()
        };
        let de_antes = c.clone();
        let cnpj_de_antes = c.emitente.cnpj.clone();
        let cnpj_novo = empresa.cnpj.trim().to_uppercase();
        let trocou = !cnpj_de_antes.is_empty() && cnpj_de_antes != cnpj_novo;
        if trocou {
            // nos dois ambientes: a do outro apareceria para a empresa nova, e sairia com o certificado dela
            for producao in [Self::ambiente(&c) == 1, Self::ambiente(&c) != 1] {
                let mut la = c.clone();
                la.sefin.ambiente = nome_do_ambiente(producao).into();
                if !existe(&self.caminho_pendente(&la)?)? {
                    continue;
                }
                let onde = if producao { "producao" } else { "teste" };
                return Err(falha(format!(
                    "ha uma nota sem confirmacao da Receita na empresa de antes, no ambiente de {onde}: nele, resolva-a em Emitir (enviar de novo ou desistir) antes de trocar o CNPJ",
                )));
            }
        }
        c.emitente = Emitente {
            cnpj: empresa.cnpj.trim().to_uppercase(),
            nome: empresa.nome.trim().to_owned(),
            inscricao_municipal: empresa.inscricao_municipal.trim().to_owned(),
            municipio: empresa.municipio.trim().to_owned(),
            op_simples: empresa.op_simples,
            regime_apuracao,
            aliquota_iss,
            serie: serie_ou_padrao(&empresa.serie),
            ..c.emitente
        };
        c.sefin.ambiente = nome_do_ambiente(empresa.producao).into();
        c.sefin.pfx = self.caminho_pfx().to_string_lossy().into_owned();
        c.notas.pasta = self.pasta_notas(&c)?.to_string_lossy().into_owned();
        c.validar().map_err(falha)?;
        std::fs::create_dir_all(&self.pasta)
            .map_err(|_| falha("nao foi possivel criar a pasta do app"))?;
        // a numeracao: so' anda para a frente (quem ja emitia por outro sistema continua de la). Conferida antes de trocar de
        // empresa: o que se recusa nao muda pasta nenhuma
        let serie = c.emitente.serie.clone();
        let atual =
            self.proximo_numero_em(c.emitente.cnpj.clone(), empresa.producao, serie.clone())?;
        if empresa.proximo_numero < atual {
            return Err(falha(format!(
                "o proximo numero nao pode voltar: neste aparelho a serie {serie} ja esta no {atual}"
            )));
        }
        if trocou {
            self.trocar_de_empresa(&de_antes, &c.emitente.cnpj)?;
            c.notas.pasta = self.pasta_notas(&c)?.to_string_lossy().into_owned();
        }
        let notas = self.notas(&c)?;
        if empresa.proximo_numero > atual {
            notas
                .definir_proximo(&serie, empresa.proximo_numero)
                .map_err(falha)?;
        }
        self.gravar_tributos(&empresa.tributos)?;
        c.salvar(&self.caminho_config()).map_err(falha)
    }

    /// Ha certificado importado?
    pub fn tem_certificado(&self) -> bool {
        self.caminho_pfx().exists()
    }

    /// Importa o `.pfx`: so' grava se a senha o abrir.
    pub fn importar_certificado(
        &self,
        pfx: Vec<u8>,
        senha: String,
    ) -> Result<ResumoCertificado, ErroMotor> {
        let pfx = zeroize::Zeroizing::new(pfx);
        if pfx.len() as u64 > rustnf_app::certificado::LIMITE_PFX {
            return Err(falha("o certificado passa de 16 MiB"));
        }
        let senha = zeroize::Zeroizing::new(senha);
        let certificado = cert_a1::carregar(&pfx, &senha).map_err(falha)?;
        let config = self.config()?;
        let resumo = ResumoCertificado::de(&certificado, documento_da_empresa(&config));
        std::fs::create_dir_all(&self.pasta)
            .map_err(|_| falha("nao foi possivel criar a pasta do app"))?;
        // o arquivo errado (vencido, ou de outra empresa) nao toma o lugar do que ja' esta no aparelho
        if !resumo.ok && self.caminho_pfx().exists() {
            return Err(falha(format!(
                "este certificado nao foi importado, e o que ja estava no aparelho continua: {}. Para usar este mesmo assim, apague antes o certificado atual",
                resumo.frase.trim_end_matches('.')
            )));
        }
        escrever_atomico(&self.caminho_pfx(), &pfx, "o certificado")?;
        Ok(resumo)
    }

    /// Abre o certificado importado com a senha.
    pub fn certificado(&self, senha: String) -> Result<ResumoCertificado, ErroMotor> {
        let c = self.abrir_certificado(senha)?;
        let config = self.config()?;
        Ok(ResumoCertificado::de(&c, documento_da_empresa(&config)))
    }

    /// Apaga o certificado importado.
    pub fn remover_certificado(&self) -> Result<(), ErroMotor> {
        match std::fs::remove_file(self.caminho_pfx()) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(_) => Err(falha("nao foi possivel apagar o certificado")),
        }
    }

    /// Uma chamada real a Sefin Nacional com o certificado e o ambiente configurados. Devolve a frase do resultado.
    pub fn testar_conexao(&self, senha: String) -> Result<String, ErroMotor> {
        let config = self.config()?;
        let certificado = self.abrir_certificado(senha)?;
        let resumo = certificado.resumo_de_agora(documento_da_empresa(&config));
        if !resumo.ok {
            return Err(falha(resumo.frase));
        }
        let cliente = rustnf_app::certificado::cliente(
            certificado,
            Self::ambiente(&config),
            config.sefin.algoritmo(),
            Duration::from_secs(config.sefin.tempo_limite_s),
            &config.sefin.leiaute,
            config.sefin.folga_relogio_s,
            &Enderecos::da_config(&config.sefin).map_err(falha)?,
        )
        .map_err(falha)?;
        let (ok, frase) = Self::runtime()?.block_on(cliente.testar());
        if ok {
            Ok(frase)
        } else {
            Err(falha(frase))
        }
    }

    /// Emite a NFS-e do servico, com a numeracao da pasta de notas. Sem resposta da Sefin, o pedido fica congelado
    /// como [`NotaPendente`] e a falha diz o que fazer.
    pub fn emitir(&self, senha: String, pedido: PedidoServico) -> Result<Emissao, ErroMotor> {
        let _vez = self.vez()?;
        let config = self.config_para_emitir()?;
        self.recusar_se_pendente(&config)?;
        let emissor = self.emissor(senha, &config)?;
        self.emitir_com(emissor.as_ref(), &config, &pedido)
    }

    /// As notas emitidas neste aparelho, no ambiente configurado, da mais recente para a mais antiga.
    pub fn notas_emitidas(&self) -> Result<Vec<NotaEmitida>, ErroMotor> {
        let config = self.config()?;
        let lista = self.notas(&config)?.listar().map_err(falha)?;
        Ok(lista.iter().map(nota_emitida).collect())
    }

    /// Gera o DANFSe (PDF) da nota, guarda ao lado do XML dela e devolve o caminho do arquivo. Nota cancelada ou
    /// substituida sai com a marca d'agua.
    pub fn danfse(&self, chave: String) -> Result<String, ErroMotor> {
        let config = self.config()?;
        let notas = self.notas(&config)?;
        let registro = notas
            .listar()
            .map_err(falha)?
            .into_iter()
            .find(|r| r.chave == chave)
            .ok_or_else(|| falha("nota nao encontrada neste aparelho"))?;
        let xml = notas.ler_xml(&chave).map_err(falha)?;
        let pdf = rustnf_app::nucleo::gerar_danfse(
            &xml,
            registro.situacao.para_danfse(),
            config.danfse.canhoto,
        )
        .map_err(falha)?;
        let caminho = notas.guardar_danfse(&chave, &pdf).map_err(falha)?;
        Ok(caminho.to_string_lossy().into_owned())
    }

    /// O caminho do XML guardado da nota (o arquivo que o contador pede).
    pub fn xml_da_nota(&self, chave: String) -> Result<String, ErroMotor> {
        let config = self.config()?;
        let caminho = self
            .notas(&config)?
            .caminho_do_xml_guardado(&chave)
            .map_err(falha)?;
        Ok(caminho.to_string_lossy().into_owned())
    }

    /// A nota que ficou sem confirmacao da Sefin no ambiente configurado, se houver.
    pub fn pendente(&self) -> Result<Option<NotaPendente>, ErroMotor> {
        let config = self.config()?;
        Ok(self
            .ler_pendente(&config)?
            .map(|(congelado, pedido, motivo)| nota_pendente(&congelado, pedido, motivo)))
    }

    /// Tenta de novo a nota sem confirmacao: o MESMO pedido (mesmo numero de DPS, mesma data e hora). Se a primeira
    /// tentativa tiver chegado a Sefin, a nota volta como autorizada, sem duplicar.
    pub fn reenviar_pendente(&self, senha: String) -> Result<Emissao, ErroMotor> {
        let _vez = self.vez()?;
        let config = self.config_para_emitir()?;
        let emissor = self.emissor(senha, &config)?;
        self.reenviar_com(emissor.as_ref(), &config)
    }

    /// Desiste da nota sem confirmacao. O numero da DPS nao avanca: a proxima nota usa o mesmo, e se a anterior
    /// existir na Sefin e' ela que volta (com o aviso do que difere).
    pub fn desistir_pendente(&self) -> Result<(), ErroMotor> {
        // com o reenvio no ar, desistir apagava o pendente que ele ainda podia precisar regravar
        let _vez = self.vez()?;
        let config = self.config()?;
        self.apagar_pendente(&config)
    }

    /// Cancela a nota autorizada deste aparelho (evento 101101, `motivo` de [`motivos_cancelamento`]). Devolve a
    /// frase do registro; a nota passa a cancelada na lista. Se a Sefin ja tinha o cancelamento (de um pedido cuja
    /// resposta se perdeu), tambem da certo. Sem resposta: a falha pede para conferir antes de pedir de novo.
    pub fn cancelar(
        &self,
        senha: String,
        chave: String,
        motivo: String,
        justificativa: String,
    ) -> Result<String, ErroMotor> {
        let _vez = self.vez()?;
        let config = self.config_para_emitir()?;
        let emissor = self.emissor(senha, &config)?;
        self.cancelar_com(emissor.as_ref(), &config, &chave, &motivo, &justificativa)
    }

    /// Confere na Sefin se a nota ja saiu de autorizada (cancelamento ou substituicao registrados). `true`: a lista
    /// deste aparelho foi atualizada; `false`: a nota segue valendo.
    pub fn conferir_cancelamento(&self, senha: String, chave: String) -> Result<bool, ErroMotor> {
        // a lista nao e' remarcada enquanto um cancelamento ou uma substituicao da mesma nota esta no ar
        let _vez = self.vez()?;
        let config = self.config_para_emitir()?;
        let emissor = self.emissor(senha, &config)?;
        self.conferir_cancelamento_com(emissor.as_ref(), &config, &chave)
    }

    /// O faturamento do ano corrente (em Brasilia) contra o teto do MEI, pela competencia das notas que
    /// valem neste aparelho, no ambiente configurado. O que foi faturado sem nota ou por outro emissor nao entra.
    pub fn limite_mei(&self) -> Result<LimiteMei, ErroMotor> {
        use chrono::Datelike;
        // o ano-calendario do Brasil, mesmo com o aparelho noutro fuso
        let ano = chrono::Utc::now()
            .with_timezone(&rustnf::nfse::base::brasilia())
            .year();
        let config = self.config()?;
        let f = self
            .notas(&config)?
            .faturamento_do_ano(ano)
            .map_err(falha)?;
        Ok(limite_mei_de(ano, &f, self.abertura_do_mei(&config, ano)))
    }

    /// Guarda o mes (1 a 12) em que o MEI abriu neste ano, para o teto proporcional; 0 = nao abriu neste ano.
    pub fn definir_abertura_do_mei(&self, mes: u32) -> Result<(), ErroMotor> {
        use chrono::Datelike;
        if mes > 12 {
            return Err(falha("escolha o mes em que o MEI abriu"));
        }
        let config = self.config()?;
        let ano = chrono::Utc::now()
            .with_timezone(&rustnf::nfse::base::brasilia())
            .year();
        std::fs::create_dir_all(&self.pasta)
            .map_err(|_| falha("nao foi possivel criar a pasta do app"))?;
        escrever_atomico(
            &self.caminho_da_abertura(&config),
            format!("{ano}-{mes:02}").as_bytes(),
            "o mes de abertura",
        )
    }

    /// Grava o pacote do mes `mes` (`AAAA-MM`) para o contador: as notas de servico pela competencia, com os XML, os
    /// eventos e a lista. Mes sem nota: falha que diz isso. No ambiente de teste as notas de teste entram, com aviso.
    pub fn pacote_do_mes(&self, mes: String) -> Result<PacoteDoMes, ErroMotor> {
        use rustnf_app::notas::{selecionar_mes_em, EmTeste, Por};
        let config = self.config()?;
        let raiz = self.pasta_notas(&config)?;
        self.notas(&config)?;
        let selecao = selecionar_mes_em(
            &raiz,
            mes.trim(),
            Por::Competencia,
            EmTeste::da_config(&config),
        )
        .map_err(falha)?;
        let (avisos, da_conta) = (selecao.avisos_da_selecao(), selecao.avisos_da_conta());
        let destino = self
            .pasta
            .join("pacotes")
            .join(format!("notas-{}.zip", mes.trim()));
        std::fs::create_dir_all(destino.parent().unwrap_or(&self.pasta))
            .map_err(|_| falha("nao foi possivel criar a pasta dos pacotes"))?;
        let resumo = selecao
            .gravar_zip(&raiz, &destino)
            .map_err(falha)?
            .ok_or_else(|| {
                let mut frases = vec!["nenhuma nota neste mes".to_string()];
                frases.extend(da_conta);
                falha(frases.join(". "))
            })?;
        Ok(PacoteDoMes {
            caminho: resumo.caminho.to_string_lossy().into_owned(),
            resumo: resumo.totais.frase(),
            avisos,
        })
    }

    /// Os dados da nota deste aparelho no formato do formulario, para comecar a substituta com eles.
    pub fn pedido_da_nota(&self, chave: String) -> Result<PedidoServico, ErroMotor> {
        let config = self.config()?;
        let xml = self.notas(&config)?.ler_xml(&chave).map_err(falha)?;
        let n = rustnf::nfse::leitura::ler_nfse(&xml).map_err(falha)?;
        Ok(PedidoServico {
            tomador_documento: n.tomador_documento,
            tomador_nome: n.tomador_nome,
            codigo_servico: n.ctribnac,
            descricao: n.descricao_servico,
            valor: n.valor_servico.trim().replace('.', ","),
            iss_retido: xml.contains("<tpRetISSQN>2</tpRetISSQN>"),
        })
    }

    /// Emite a nota que substitui a nota `chave` (autorizada, deste aparelho): uma DPS nova com o grupo de
    /// substituicao (`motivo` de [`motivos_substituicao`]; `texto` opcional, de 15 a 255 caracteres). Autorizada a
    /// substituta, a Sefin registra a substituicao da antiga, que sai da lista das que valem. Sem resposta, fica
    /// pendente como qualquer nota, com a substituicao junto.
    pub fn substituir(
        &self,
        senha: String,
        chave: String,
        motivo: String,
        texto: String,
        pedido: PedidoServico,
    ) -> Result<Emissao, ErroMotor> {
        let _vez = self.vez()?;
        let config = self.config_para_emitir()?;
        let emissor = self.emissor(senha, &config)?;
        self.substituir_com(emissor.as_ref(), &config, &chave, &motivo, &texto, &pedido)
    }

    /// Os clientes salvos, em ordem de nome. `busca` filtra pelo nome (sem acento nem maiusculas) ou pelo documento.
    pub fn clientes(&self, busca: String) -> Result<Vec<ClienteSalvo>, ErroMotor> {
        let lista = self.cadastros()?.clientes().listar(&busca).map_err(falha)?;
        Ok(lista.into_iter().map(cliente_salvo).collect())
    }

    /// Salva o tomador para as proximas notas. O mesmo documento troca o cadastro que ja existe (o nome novo vale);
    /// documento novo cria um, com o nome como apelido.
    pub fn salvar_cliente(
        &self,
        documento: String,
        nome: String,
    ) -> Result<ClienteSalvo, ErroMotor> {
        let documento: String = documento
            .chars()
            .filter(char::is_ascii_alphanumeric)
            .collect::<String>()
            .to_uppercase();
        let nome = nome.trim().to_owned();
        // ler, escolher criar ou trocar e gravar dentro da trava da pasta: duas telas ao mesmo tempo liam a lista sem
        // o tomador e criavam dois com o mesmo documento
        let gravado = self
            .cadastros()?
            .clientes()
            .gravar_pela_lista(|lista| {
                let existente = lista
                    .iter()
                    .find(|c| !documento.is_empty() && c.documento == documento);
                let (apelido, substitui) = match existente {
                    Some(c) => (c.apelido.clone(), Some(c.apelido.clone())),
                    None => {
                        let chaves: Vec<String> = lista.iter().map(|c| c.apelido.clone()).collect();
                        (apelido_livre(&nome, &documento, &chaves), None)
                    }
                };
                let cliente = Cliente {
                    apelido,
                    documento,
                    nome,
                    ..Cliente::default()
                };
                Ok((cliente, substitui))
            })
            .map_err(falha)?;
        Ok(cliente_salvo(gravado))
    }

    /// Apaga o cliente salvo de apelido exato.
    pub fn apagar_cliente(&self, apelido: String) -> Result<(), ErroMotor> {
        self.cadastros()?
            .clientes()
            .apagar(&apelido)
            .map(|_| ())
            .map_err(falha)
    }

    /// Os servicos salvos, em ordem de descricao. `busca` filtra pela descricao (sem acento nem maiusculas).
    pub fn servicos(&self, busca: String) -> Result<Vec<ServicoSalvo>, ErroMotor> {
        let lista = self.cadastros()?.servicos().listar(&busca).map_err(falha)?;
        Ok(lista.into_iter().map(servico_salvo).collect())
    }

    /// Salva o servico para as proximas notas. A mesma descricao com o mesmo codigo troca o que ja existe (o valor
    /// novo vale); senao cria um, com a descricao encurtada como chave.
    pub fn salvar_servico(
        &self,
        codigo_servico: String,
        descricao: String,
        valor: String,
    ) -> Result<ServicoSalvo, ErroMotor> {
        let ctribnac: String = codigo_servico
            .chars()
            .filter(char::is_ascii_digit)
            .collect();
        let descricao = descricao.trim().to_owned();
        let gravado = self
            .cadastros()?
            .servicos()
            .gravar_pela_lista(|lista| {
                let existente = lista.iter().find(|s| {
                    s.ctribnac == ctribnac && s.descricao.to_lowercase() == descricao.to_lowercase()
                });
                let (codigo, substitui) = match existente {
                    Some(s) => (s.codigo.clone(), Some(s.codigo.clone())),
                    None => {
                        let chaves: Vec<String> = lista.iter().map(|s| s.codigo.clone()).collect();
                        (apelido_livre(&descricao, &ctribnac, &chaves), None)
                    }
                };
                let servico = Servico {
                    codigo,
                    descricao,
                    ctribnac,
                    valor: valor.trim().replace(',', "."),
                    ..Servico::default()
                };
                Ok((servico, substitui))
            })
            .map_err(falha)?;
        Ok(servico_salvo(gravado))
    }

    /// Apaga o servico salvo de chave exata.
    pub fn apagar_servico(&self, codigo: String) -> Result<(), ErroMotor> {
        self.cadastros()?
            .servicos()
            .apagar(&codigo)
            .map(|_| ())
            .map_err(falha)
    }

    /// As notas mensais no mes de hoje (em Brasilia), na ordem do dia do lembrete. O lembrete do aparelho mostra as
    /// `devida`; a nota nunca e' emitida daqui: a tela abre o formulario preenchido para a pessoa revisar.
    pub fn mensais(&self) -> Result<Vec<NotaMensal>, ErroMotor> {
        self.mensais_em(hoje_em_brasilia())
    }

    /// Cria ou troca uma nota mensal. `apelido_antigo` vazio = nova; o mesmo apelido = troca os dados (o mes ja
    /// feito continua feito); outro apelido = renomeia. `valor` vazio = a confirmar a cada mes.
    #[allow(clippy::too_many_arguments)]
    pub fn salvar_mensal(
        &self,
        apelido_antigo: String,
        apelido: String,
        tomador_documento: String,
        tomador_nome: String,
        codigo_servico: String,
        descricao: String,
        valor: String,
        dia: u8,
        // vazio = a pessoa nao respondeu: a nota de todo mes segue sem dizer, e a tela segue perguntando
        iss_retido: Option<bool>,
    ) -> Result<(), ErroMotor> {
        // ler, conferir e gravar de uma vez so', dentro da trava da pasta (marcar o mes feito no meio perderia a
        // marca); renomear troca no lugar, sem passar por duas notas
        self.cadastros()?
            .mensais()
            .gravar_pela_lista(|lista| {
                let antigo = if apelido_antigo.trim().is_empty() {
                    None
                } else {
                    Some(
                        Conjunto::achar(lista, &apelido_antigo)
                            .ok_or_else(mensal_nao_encontrada)?,
                    )
                };
                let nova = Mensal {
                    apelido,
                    tomador_documento,
                    tomador_nome,
                    ctribnac: codigo_servico,
                    descricao,
                    valor,
                    dia,
                    iss_retido,
                    feita: antigo.map(|a| a.feita.clone()).unwrap_or_default(),
                    feita_chave: antigo.map_or_else(String::new, |a| a.feita_chave.clone()),
                    feita_em_teste: antigo.is_some_and(|a| a.feita_em_teste),
                };
                Ok((nova, antigo.map(|a| a.apelido.clone())))
            })
            .map(|_| ())
            .map_err(falha)
    }

    /// Apaga a nota mensal de apelido exato.
    pub fn apagar_mensal(&self, apelido: String) -> Result<(), ErroMotor> {
        self.cadastros()?
            .mensais()
            .apagar(&apelido)
            .map(|_| ())
            .map_err(falha)
    }

    /// Da a nota mensal deste mes (em Brasilia) como feita: o lembrete para ate o mes que vem. A tela chama depois
    /// da nota autorizada, com a `chave` dela (a nota de teste nao faz o mes na producao, e a cancelada deixa de faze-lo), e
    /// com a chave vazia quando a pessoa diz que ja fez (por outro emissor, por exemplo).
    pub fn marcar_mensal_feita(&self, apelido: String, chave: String) -> Result<(), ErroMotor> {
        self.marcar_mensal_em(&apelido, chave.trim(), hoje_em_brasilia())
    }
}

fn cliente_salvo(c: Cliente) -> ClienteSalvo {
    ClienteSalvo {
        apelido: c.apelido,
        documento: c.documento,
        nome: c.nome,
    }
}

fn servico_salvo(s: Servico) -> ServicoSalvo {
    ServicoSalvo {
        codigo: s.codigo,
        descricao: s.descricao,
        codigo_servico: s.ctribnac,
        valor: s.valor.replace('.', ","),
    }
}

/// O que a tela acrescenta quando a nota fica sem confirmacao.
const AVISO_CANCELAMENTO: &str =
    "O cancelamento PODE ter sido registrado. Use Conferir o cancelamento antes de pedir de novo.";

/// O que a tela mostra de um resultado que nao deu certo: a frase e, sem mensagens da Sefin, o detalhe tecnico.
fn texto_da_falha(r: &Resultado) -> String {
    let mut texto = r.frase.clone();
    if r.erros.is_empty() {
        if let Some(d) = detalhe_tecnico(r) {
            texto = format!("{texto}\n\nDetalhe tecnico (HTTP {}): {d}", r.http);
        }
    }
    texto
}

const MOTIVO_INTERROMPIDO: &str = "o app foi fechado durante o envio, antes da resposta da Receita";
const AVISO_SEM_CONEXAO: &str =
    "Sem resposta da Receita: confira a internet. O pedido ficou guardado como pendente e a nota PODE ter sido emitida. \
     Quando a conexao voltar, use Tentar de novo (o mesmo pedido, sem duplicar) antes de emitir outra.";
/// O detalhe da biblioteca quando o TCP com a Receita (ou com o proxy) nem abriu.
const CONEXAO_NAO_ABRIU: &str = "rede: sem conexao";
const AVISO_NADA_SAIU: &str =
    "Sem internet: nada foi enviado e nenhuma nota foi emitida. Quando a conexao voltar, toque em Emitir de novo.";
const AVISO_CONEXAO_SEGURA: &str =
    "A conexao segura com a Receita falhou: confira a data e a hora do aparelho e a validade do certificado. O pedido ficou \
     guardado como pendente e a nota PODE ter sido emitida: use Tentar de novo (o mesmo pedido, sem duplicar) antes de emitir \
     outra.";
const AVISO_PENDENTE: &str =
    "A nota PODE ter sido emitida. Ela ficou guardada como pendente: use Tentar de novo \
     (o mesmo pedido, sem duplicar) antes de emitir outra.";

/// A Sefin nao respondeu (ou nao confirmou): a nota PODE ter sido emitida. Recusa local (nada saiu: sem HTTP e sem
/// detalhe) nao conta.
fn sem_resposta(r: &Resultado) -> bool {
    match r.status {
        Status::Pendente | Status::Indisponivel | Status::NaoEncontrada => true,
        Status::Erro => !(r.http == 0 && r.detalhe.is_empty()),
        _ => false,
    }
}

fn nota_pendente(congelado: &Value, pedido: PedidoServico, motivo: String) -> NotaPendente {
    let texto = |campo: &str| match &congelado[campo] {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        _ => String::new(),
    };
    NotaPendente {
        pedido,
        serie: texto("serie"),
        numero_dps: texto("numero").parse().unwrap_or_default(),
        emissao: texto("emissao"),
        motivo,
    }
}

fn nota_emitida(r: &Registro) -> NotaEmitida {
    NotaEmitida {
        chave: r.chave.clone(),
        numero: r.numero.clone(),
        serie: r.serie.clone(),
        numero_dps: r.numero_dps.clone(),
        data: r.emissao.chars().take(10).collect(),
        valor: valor_para_tela(&r.valor_servico),
        situacao: r.situacao.texto().to_owned(),
        tomador_documento: r.tomador_documento.clone(),
        tomador_nome: r.tomador_nome.clone(),
    }
}

/// `1234.5` -> `1.234,50`. O que nao for numero volta como veio.
fn valor_para_tela(valor: &str) -> String {
    let v = valor.trim();
    let (inteiro, fracao) = v.split_once('.').unwrap_or((v, ""));
    if inteiro.is_empty()
        || fracao.len() > 2
        || !inteiro.bytes().all(|b| b.is_ascii_digit())
        || !fracao.bytes().all(|b| b.is_ascii_digit())
    {
        return v.to_owned();
    }
    let inteiro = inteiro.trim_start_matches('0');
    let inteiro = if inteiro.is_empty() { "0" } else { inteiro };
    let mut agrupado = String::new();
    for (i, c) in inteiro.chars().enumerate() {
        if i > 0 && (inteiro.len() - i) % 3 == 0 {
            agrupado.push('.');
        }
        agrupado.push(c);
    }
    format!("{agrupado},{fracao:0<2}")
}

fn mensal_nao_encontrada() -> rustnf_app::erro::Erro {
    rustnf_app::erro::Erro::NaoEncontrada("nota mensal nao encontrada".into())
}

/// Teto da chave de um cadastro (o `apelido` da lib aceita ate 60 caracteres).
const TETO_CHAVE: usize = 60;

/// Uma chave de cadastro a partir de um texto (o nome do cliente, a descricao do servico): sem barra nem quebra de
/// linha, encurtada, e com o final de `distintivo` quando ja ha outra igual (sem diferenca de maiusculas).
fn apelido_livre(texto: &str, distintivo: &str, existentes: &[String]) -> String {
    let limpo: String = texto
        .chars()
        .map(|c| {
            if c.is_control() || matches!(c, '/' | '\\') {
                ' '
            } else {
                c
            }
        })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let encurtar = |t: &str, teto: usize| {
        t.chars()
            .take(teto)
            .collect::<String>()
            .trim_end()
            .to_owned()
    };
    let ocupado = |t: &str| {
        existentes
            .iter()
            .any(|e| e.to_lowercase() == t.to_lowercase())
    };
    let base = encurtar(&limpo, TETO_CHAVE);
    if !ocupado(&base) {
        return base;
    }
    let fim: String = distintivo
        .chars()
        .rev()
        .take(4)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    for n in 1u32.. {
        let sufixo = if n == 1 {
            format!(" ({fim})")
        } else {
            format!(" ({fim}-{n})")
        };
        let candidato = format!(
            "{}{sufixo}",
            encurtar(&limpo, TETO_CHAVE - sufixo.chars().count())
        );
        if !ocupado(&candidato) {
            return candidato;
        }
    }
    unreachable!("ha sempre um sufixo livre")
}

fn montar_pedido(p: &PedidoServico) -> Value {
    let mut pedido = serde_json::json!({
        "servico": {
            "ctribnac": p.codigo_servico.trim(),
            "descricao": p.descricao.trim(),
        },
        "valores": {
            "servico": p.valor.trim().replace(',', "."),
            "municipal": { "tributacao": 1, "retencao": if p.iss_retido { 2 } else { 1 } },
        },
    });
    let documento = so_alfanumericos(&p.tomador_documento);
    if !documento.is_empty() {
        pedido["tomador"] = serde_json::json!({
            "documento": documento.to_uppercase(),
            "nome": p.tomador_nome.trim(),
        });
    }
    pedido
}

/// Teto do detalhe tecnico (a resposta crua da Sefin) anexado a uma falha.
const TETO_DETALHE: usize = 1500;

/// O que a Sefin respondeu, cru, para quem precisa pedir ajuda: so' quando a resposta nao virou uma
/// mensagem que a tela ja mostra.
fn detalhe_tecnico(r: &Resultado) -> Option<String> {
    let mut d = match &r.corpo {
        Some(c) => c.to_string(),
        None if !r.detalhe.is_empty() => r.detalhe.clone(),
        None => return None,
    };
    if d.len() > TETO_DETALHE {
        let mut corte = TETO_DETALHE;
        while !d.is_char_boundary(corte) {
            corte -= 1;
        }
        d.truncate(corte);
        d.push_str("...");
    }
    Some(d)
}

fn emissao_de(e: &Emitida) -> Result<Emissao, ErroMotor> {
    let r = &e.resultado;
    if r.status != Status::Autorizada {
        return Err(falha(texto_da_falha(r)));
    }
    let com_aviso = |texto: String| match e.aviso {
        Some(aviso) => format!("{texto}\n{aviso}"),
        None => texto,
    };
    // a nota que ja existia nao e' a deste pedido, ou nao vale mais: para a tela, a emissao falhou
    if !e.diferencas.is_empty() {
        let sem_valor = matches!(
            e.situacao,
            Some(Situacao::Cancelada | Situacao::Substituida)
        );
        return Err(falha(com_aviso(if sem_valor {
            r.frase.clone()
        } else {
            format!(
                "Este numero de DPS ja tinha gerado outra NFS-e, com dados diferentes ({}): a nota deste pedido NAO foi \
                 emitida. Emita de novo: ela sai com o numero seguinte.",
                e.diferencas.join(", ")
            )
        })));
    }
    let resumo = com_aviso(r.frase.clone());
    let json = rustnf_app::emissao::resultado_json(r)
        .map(|v| serde_json::to_string_pretty(&v).unwrap_or_default())
        .unwrap_or_default();
    Ok(Emissao {
        situacao: if r.recuperada && e.situacao.is_none() {
            "nao_conferida".into()
        } else {
            Situacao::Autorizada.texto().into()
        },
        chave: r.chave.clone(),
        numero: r
            .nfse
            .as_ref()
            .map(|n| n.numero.clone())
            .unwrap_or_default(),
        resumo,
        json,
    })
}

#[cfg(test)]
mod testes {
    use super::*;

    struct Pasta(PathBuf);

    impl Pasta {
        fn nova(nome: &str) -> Self {
            let p = std::env::temp_dir().join(format!("rustnf-ffi-{nome}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&p);
            std::fs::create_dir_all(&p).unwrap();
            Self(p)
        }
        fn texto(&self) -> String {
            self.0.to_string_lossy().into_owned()
        }
    }

    impl Drop for Pasta {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn dia(a: i32, m: u32, d: u32) -> chrono::NaiveDate {
        chrono::NaiveDate::from_ymd_opt(a, m, d).unwrap()
    }

    /// Marcar o mes feito e trocar os dados da mesma nota mensal ao mesmo tempo: a marca nao se perde (a troca le a
    /// nota dentro da trava da pasta, nao antes dela).
    #[test]
    fn marcar_e_trocar_a_mensal_ao_mesmo_tempo_nao_perde_a_marca() {
        let pasta = Pasta::nova("mensais-juntos");
        let motor = Motor::novo(pasta.texto());
        let salvar = |antigo: &str, descricao: String| {
            motor.salvar_mensal(
                antigo.into(),
                "Ana corte".into(),
                "52998224725".into(),
                "Ana Souza".into(),
                "060101".into(),
                descricao,
                String::new(),
                10,
                Some(false),
            )
        };
        salvar("", "Corte 0".into()).unwrap();
        std::thread::scope(|s| {
            for i in 0..16 {
                let (salvar, motor) = (&salvar, &motor);
                s.spawn(move || {
                    if i == 4 {
                        motor
                            .marcar_mensal_em("ana corte", "", dia(2026, 10, 30))
                            .unwrap();
                    } else {
                        salvar("Ana corte", format!("Corte {i}")).unwrap();
                    }
                });
            }
        });
        let l = motor.mensais_em(dia(2026, 10, 30)).unwrap();
        assert_eq!(l.len(), 1);
        assert!(l[0].feita);
    }

    #[test]
    fn nota_mensal_salva_marca_renomeia_e_apaga() {
        let pasta = Pasta::nova("mensais");
        let motor = Motor::novo(pasta.texto());
        motor
            .salvar_mensal(
                String::new(),
                "Ana corte".into(),
                "529.982.247-25".into(),
                "Ana Souza".into(),
                "06.01.01".into(),
                "Corte de cabelo".into(),
                String::new(),
                31,
                None,
            )
            .unwrap();
        // 31/10/2026 e' sabado e a frente sairia do mes: volta para sexta 30/10
        let l = motor.mensais_em(dia(2026, 10, 30)).unwrap();
        assert_eq!(
            l[0].iss_retido, None,
            "ninguem respondeu, e a tela pergunta"
        );
        assert_eq!(l.len(), 1);
        let m = &l[0];
        assert_eq!(
            (
                m.lembrete.as_str(),
                m.valor.as_str(),
                m.codigo_servico.as_str()
            ),
            ("2026-10-30", "", "060101")
        );
        assert!(m.devida && !m.feita);
        assert!(!motor.mensais_em(dia(2026, 10, 29)).unwrap()[0].devida);

        motor
            .marcar_mensal_em("ANA CORTE", "", dia(2026, 10, 30))
            .unwrap();
        let m = &motor.mensais_em(dia(2026, 10, 30)).unwrap()[0];
        assert!(m.feita && !m.devida);
        // o mes seguinte comeca sem a marca
        assert!(!motor.mensais_em(dia(2026, 11, 30)).unwrap()[0].feita);

        // trocar os dados mantem o mes feito; renomear tambem
        motor
            .salvar_mensal(
                "Ana corte".into(),
                "Ana corte".into(),
                "52998224725".into(),
                "Ana Souza".into(),
                "060101".into(),
                "Corte e escova".into(),
                "80,5".into(),
                5,
                Some(false),
            )
            .unwrap();
        motor
            .salvar_mensal(
                "Ana corte".into(),
                "Ana".into(),
                "52998224725".into(),
                "Ana Souza".into(),
                "060101".into(),
                "Corte e escova".into(),
                "80,5".into(),
                5,
                Some(false),
            )
            .unwrap();
        let l = motor.mensais_em(dia(2026, 10, 30)).unwrap();
        assert_eq!(l[0].iss_retido, Some(false));
        assert_eq!(l.len(), 1);
        assert_eq!(
            (l[0].apelido.as_str(), l[0].valor.as_str(), l[0].feita),
            ("Ana", "80,5", true)
        );

        // o mesmo apelido de novo como nota nova e' recusado; apagar some com ela
        assert!(motor
            .salvar_mensal(
                String::new(),
                "ana".into(),
                String::new(),
                String::new(),
                "060101".into(),
                "Outra".into(),
                String::new(),
                1,
                Some(false),
            )
            .is_err());
        assert!(motor
            .marcar_mensal_em("Ninguem", "", dia(2026, 10, 30))
            .is_err());
        motor.apagar_mensal("Ana".into()).unwrap();
        assert!(motor.mensais().unwrap().is_empty());
    }

    #[test]
    fn cnpj_e_versao() {
        assert!(cnpj_valido("11222333000181".into()));
        assert!(!cnpj_valido("11222333000180".into()));
        assert!(cpf_valido("52998224725".into()));
        assert_eq!(versao(), env!("CARGO_PKG_VERSION"));
        assert!(openssl_versao().starts_with("OpenSSL"));
    }

    #[test]
    fn empresa_nova_e_mei_restrita_e_salva_e_volta() {
        let pasta = Pasta::nova("empresa");
        let motor = Motor::novo(pasta.texto());
        let e = motor.empresa().unwrap();
        assert_eq!(e.op_simples, 2);
        assert!(!e.producao);
        assert_eq!(e.serie, "1");
        assert_eq!(e.proximo_numero, 1);
        let e = Empresa {
            cnpj: "11222333000181".into(),
            nome: "EMPRESA TESTE".into(),
            inscricao_municipal: String::new(),
            municipio: "3550308".into(),
            op_simples: 2,
            regime_apuracao: 0,
            tributos: Tributos::default(),
            aliquota_iss: String::new(),
            producao: false,
            serie: String::new(),
            proximo_numero: 1,
        };
        motor.salvar_empresa(e.clone()).unwrap();
        let lida = motor.empresa().unwrap();
        assert_eq!(lida.cnpj, "11222333000181");
        assert_eq!(lida.municipio, "3550308");
        assert_eq!(lida.op_simples, 2);
        assert_eq!(lida.serie, "1");

        // quem ja emitia por outro sistema continua de la; voltar e' recusado
        motor
            .salvar_empresa(Empresa {
                proximo_numero: 42,
                ..e.clone()
            })
            .unwrap();
        assert_eq!(motor.empresa().unwrap().proximo_numero, 42);
        let erro = motor
            .salvar_empresa(Empresa {
                proximo_numero: 5,
                ..e.clone()
            })
            .unwrap_err();
        assert!(erro.to_string().contains("nao pode voltar"));

        // a producao tem numeracao propria
        let p = motor
            .salvar_empresa(Empresa {
                producao: true,
                proximo_numero: 1,
                ..e
            })
            .and_then(|()| motor.empresa())
            .unwrap();
        assert!(p.producao);
        assert_eq!(p.proximo_numero, 1);
    }

    #[test]
    fn importar_so_grava_com_a_senha_certa_e_nao_vaza() {
        let pasta = Pasta::nova("cert");
        let motor = Motor::novo(pasta.texto());
        let pfx = cert_a1::gerar_teste(
            "11222333000181",
            "EMPRESA TESTE",
            "certa",
            365,
            false,
            false,
            chrono::Utc::now(),
        )
        .unwrap();
        let erro = motor
            .importar_certificado(pfx.clone(), "errada".into())
            .unwrap_err();
        assert!(!erro.to_string().contains("errada"));
        assert!(!motor.tem_certificado());
        let r = motor.importar_certificado(pfx, "certa".into()).unwrap();
        assert_eq!(r.documento, "11222333000181");
        // o vencido, escolhido por engano, nao toma o lugar do que ja' funciona
        let vencido = cert_a1::gerar_teste(
            "11222333000181",
            "EMPRESA TESTE",
            "outra",
            -1,
            false,
            false,
            chrono::Utc::now(),
        )
        .unwrap();
        let erro = motor
            .importar_certificado(vencido, "outra".into())
            .unwrap_err();
        assert!(erro.to_string().contains("continua"), "{erro}");
        assert!(motor.certificado("certa".into()).is_ok());
        assert!(motor.tem_certificado());
        assert!(motor.certificado("certa".into()).is_ok());
        motor.remover_certificado().unwrap();
        assert!(!motor.tem_certificado());
    }

    #[test]
    fn pedido_tira_mascara_e_omite_tomador_vazio() {
        let p = PedidoServico {
            tomador_documento: "529.982.247-25".into(),
            tomador_nome: " Maria ".into(),
            codigo_servico: "140101".into(),
            descricao: "Revisao".into(),
            valor: "150,50".into(),
            iss_retido: false,
        };
        let v = montar_pedido(&p);
        assert_eq!(v["tomador"]["documento"], "52998224725");
        assert_eq!(v["tomador"]["nome"], "Maria");
        assert_eq!(v["valores"]["servico"], "150.50");
        let sem = montar_pedido(&PedidoServico {
            tomador_documento: String::new(),
            ..p
        });
        assert!(sem.get("tomador").is_none());
    }

    #[test]
    fn cliente_salvo_pelo_documento_troca_e_nao_duplica() {
        let pasta = Pasta::nova("clientes");
        let motor = Motor::novo(pasta.texto());
        assert!(motor.clientes(String::new()).unwrap().is_empty());
        let a = motor
            .salvar_cliente("529.982.247-25".into(), " Maria Silva ".into())
            .unwrap();
        assert_eq!(
            (a.apelido.as_str(), a.documento.as_str(), a.nome.as_str()),
            ("Maria Silva", "52998224725", "Maria Silva")
        );
        // o mesmo documento de novo: troca o nome, nao cria outro
        let b = motor
            .salvar_cliente("52998224725".into(), "Maria S. Souza".into())
            .unwrap();
        assert_eq!(b.apelido, "Maria Silva");
        let lista = motor.clientes(String::new()).unwrap();
        assert_eq!(lista.len(), 1);
        assert_eq!(lista[0].nome, "Maria S. Souza");
        // outro documento com o mesmo nome: outra chave, com o final do documento
        let c = motor
            .salvar_cliente("11222333000181".into(), "maria silva".into())
            .unwrap();
        assert_eq!(c.apelido, "maria silva (0181)");
        assert_eq!(motor.clientes("0181".into()).unwrap().len(), 1);
        assert_eq!(motor.clientes("MARIA".into()).unwrap().len(), 2);
        // documento errado volta em palavras, sem gravar
        assert!(motor
            .salvar_cliente("52998224700".into(), "X".into())
            .is_err());
        motor.apagar_cliente("Maria Silva".into()).unwrap();
        assert_eq!(motor.clientes(String::new()).unwrap().len(), 1);
    }

    /// Duas telas salvando o mesmo tomador novo ao mesmo tempo: ler-conferir-gravar de uma vez so'. Sem a trava, as
    /// duas liam a lista sem ele, as duas pediam "criar" e a segunda voltava "ja existe" em vez de trocar.
    #[test]
    fn cliente_e_servico_salvos_ao_mesmo_tempo_nao_falham() {
        let pasta = Pasta::nova("clientes-juntos");
        let motor = Motor::novo(pasta.texto());
        let resultados: Vec<bool> = std::thread::scope(|s| {
            let tarefas: Vec<_> = (0..16)
                .map(|i| {
                    let motor = &motor;
                    s.spawn(move || {
                        let c = motor.salvar_cliente("52998224725".into(), format!("Maria {i}"));
                        let v = motor.salvar_servico(
                            "14.01.01".into(),
                            "Revisao do ar-condicionado".into(),
                            format!("{i}.00"),
                        );
                        c.is_ok() && v.is_ok()
                    })
                })
                .collect();
            tarefas.into_iter().map(|t| t.join().unwrap()).collect()
        });
        assert!(resultados.iter().all(|ok| *ok), "{resultados:?}");
        assert_eq!(motor.clientes(String::new()).unwrap().len(), 1);
        assert_eq!(motor.servicos(String::new()).unwrap().len(), 1);
    }

    #[test]
    fn servico_salvo_pela_descricao_troca_o_valor() {
        let pasta = Pasta::nova("servicos");
        let motor = Motor::novo(pasta.texto());
        let s = motor
            .salvar_servico(
                "14.01.01".into(),
                "Revisao do ar-condicionado".into(),
                "150,5".into(),
            )
            .unwrap();
        assert_eq!(s.codigo_servico, "140101");
        assert_eq!(s.valor, "150,5");
        let t = motor
            .salvar_servico(
                "140101".into(),
                "revisao do ar-condicionado".into(),
                "180,00".into(),
            )
            .unwrap();
        assert_eq!(t.codigo, s.codigo);
        let lista = motor.servicos(String::new()).unwrap();
        assert_eq!(lista.len(), 1);
        assert_eq!(lista[0].valor, "180,00");
        // sem valor de costume tambem serve; codigo de servico errado e' recusado
        assert!(motor
            .salvar_servico("140101".into(), "Limpeza".into(), String::new())
            .is_ok());
        assert!(motor
            .salvar_servico("1401".into(), "Outro".into(), String::new())
            .is_err());
        assert_eq!(motor.servicos("CONDICIONADO".into()).unwrap().len(), 1);
        motor.apagar_servico(s.codigo).unwrap();
        assert_eq!(motor.servicos(String::new()).unwrap().len(), 1);
    }

    const NFSE_BASE: &str = include_str!("../../rustnf-cli/exemplos/nfse.xml");

    /// A NFS-e de exemplo com uma chave de digito verificador certo (a do exemplo nao tem). Cada nota autorizada do emissor de teste tem numero (e chave) proprio.
    fn nfse_numero(numero: u64) -> String {
        let chave = rustnf::chave_dfe::montar_nfse(
            1_400_159,
            "11222333000181",
            numero,
            "2609",
            Some(97_579_757),
            2,
        )
        .unwrap();
        // o tomador do exemplo tem CNPJ de digito errado: a substituta o repete e a montagem o recusaria (vai o CPF ficticio)
        NFSE_BASE
            .replace("14001591299999999999999000000000000022097579757684", &chave)
            .replace("<CNPJ>33444555000172</CNPJ>", "<CPF>52998224725</CPF>")
    }

    /// O que o emissor de teste recebeu de cada DPS: serie, numero, `dhEmi` e competencia.
    type Recebida = (String, String, Option<String>, Option<String>);

    /// Responde, em ordem, os status da fila (sem rede) e anota cada DPS recebida.
    struct Gravador {
        fila: std::sync::Mutex<Vec<(Status, u16, &'static str)>>,
        recebidas: std::sync::Mutex<Vec<Recebida>>,
        /// a chave da nota substituida de cada DPS recebida (vazia = nao substitui)
        substituidas: std::sync::Mutex<Vec<String>>,
        /// o prestador e os tributos do municipio de cada DPS recebida
        prestadores: std::sync::Mutex<Vec<String>>,
        /// quantas notas ja autorizou: cada uma sai com numero (e chave) proprio
        autorizadas: std::sync::atomic::AtomicU64,
        /// respostas do cancelamento e da conferencia, em ordem
        eventos: std::sync::Mutex<Vec<Resultado>>,
        /// a nota ja existia na Sefin com o numero da DPS
        recuperada: bool,
        /// o XML da nota diz qual ela substituiu
        cita_a_substituida: bool,
        /// durante o envio, o pendente vira uma pasta: depois ele nao se apaga
        prende_o_pendente: Option<PathBuf>,
    }

    impl Gravador {
        fn novo(fila: &[(Status, u16, &'static str)]) -> Self {
            Self {
                fila: std::sync::Mutex::new(fila.iter().rev().copied().collect()),
                recebidas: std::sync::Mutex::new(Vec::new()),
                substituidas: std::sync::Mutex::new(Vec::new()),
                prestadores: std::sync::Mutex::new(Vec::new()),
                autorizadas: std::sync::atomic::AtomicU64::new(0),
                eventos: std::sync::Mutex::new(Vec::new()),
                recuperada: false,
                cita_a_substituida: false,
                prende_o_pendente: None,
            }
        }

        fn com_eventos(mut self, eventos: Vec<Resultado>) -> Self {
            self.eventos = std::sync::Mutex::new(eventos.into_iter().rev().collect());
            self
        }

        fn evento(&self) -> Resultado {
            self.eventos
                .lock()
                .unwrap()
                .pop()
                .expect("sem resposta de evento")
        }
    }

    /// Uma resposta de evento sem nota: so' o status, a frase e, se houver, o XML do evento.
    fn resposta(status: Status, xml: &str) -> Resultado {
        Resultado {
            status,
            frase: format!("evento de teste {status:?}"),
            chave: String::new(),
            id_dps: String::new(),
            nfse: None,
            xml_assinado: String::new(),
            xml_retorno: xml.to_owned(),
            erros: Vec::new(),
            alertas: Vec::new(),
            http: if status == Status::Pendente { 0 } else { 200 },
            recuperada: false,
            corpo: None,
            detalhe: String::new(),
        }
    }

    #[test]
    fn a_nota_que_ja_existia_so_passa_por_emitida_se_for_a_do_pedido() {
        let nota = |recuperada, situacao, diferencas: &[&'static str]| {
            emissao_de(&Emitida {
                resultado: Resultado {
                    recuperada,
                    ..resposta(Status::Autorizada, "")
                },
                numero_dps: None,
                guardada: None,
                aviso: None,
                sem_resposta: None,
                diferencas: diferencas.to_vec(),
                situacao,
            })
        };
        let vale = Some(Situacao::Autorizada);
        assert_eq!(nota(false, None, &[]).unwrap().situacao, "autorizada");
        assert_eq!(nota(true, vale, &[]).unwrap().situacao, "autorizada");
        // sem resposta sobre o cancelamento, nao se diz que ela vale
        assert_eq!(nota(true, None, &[]).unwrap().situacao, "nao_conferida");
        let e = nota(true, vale, &["tomador"]).unwrap_err().to_string();
        assert!(e.contains("(tomador)") && e.contains("NAO foi"), "{e}");
    }

    /// Na tela, `Ok` e' "Nota autorizada", salva o cliente e da' a nota do mes por feita.
    #[test]
    fn a_nota_antiga_cancelada_nao_chega_a_tela_como_emitida() {
        let (_p, motor, config) = com_empresa("ja-cancelada");
        let gravador = Gravador {
            recuperada: true,
            ..Gravador::novo(&[(Status::Autorizada, 200, "")])
                .com_eventos(vec![resposta(Status::Ok, "")])
        };
        let e = motor
            .emitir_com(&gravador, &config, &servico())
            .unwrap_err();
        assert!(
            e.to_string().contains("esta cancelada") && e.to_string().contains("NAO foi emitida"),
            "{e}"
        );
        assert!(motor.pendente().unwrap().is_none());
        // a proxima sai com o numero seguinte
        assert_eq!(motor.empresa().unwrap().proximo_numero, 2);
        // o pendente que nao se apaga (no lugar dele, uma pasta) nao fica calado
        let gravador = Gravador {
            recuperada: true,
            prende_o_pendente: Some(motor.caminho_pendente(&config).unwrap()),
            ..Gravador::novo(&[(Status::Autorizada, 200, "")])
                .com_eventos(vec![resposta(Status::Ok, "")])
        };
        let e = motor
            .emitir_com(&gravador, &config, &servico())
            .unwrap_err();
        assert!(e.to_string().contains("pendente nao foi apagado"), "{e}");
        // e com ele sem abrir, nada mais sai: pode haver uma nota sem confirmacao ali
        let gravador = Gravador::novo(&[(Status::Autorizada, 200, "")]);
        let e = motor
            .emitir_com(&gravador, &config, &servico())
            .unwrap_err();
        assert!(e.to_string().contains("ler a nota pendente"), "{e}");
        assert!(gravador.recebidas.lock().unwrap().is_empty());
    }

    /// A substituta autorizada sem resposta e cancelada depois ja' tirou a original de valor; a nota antiga que so' tem o
    /// mesmo numero de DPS, nao.
    #[test]
    fn a_substituta_ja_cancelada_so_marca_a_original_que_ela_cita() {
        for (cita, situacao) in [(true, "substituida"), (false, "autorizada")] {
            let (_p, motor, config) = com_empresa_da_nota(&format!("subst-cancelada-{cita}"));
            let gravador = Gravador::novo(&[(Status::Autorizada, 200, "")]);
            let original = motor
                .emitir_com(&gravador, &config, &servico())
                .unwrap()
                .chave;
            let pedido = motor.pedido_da_nota(original.clone()).unwrap();
            let gravador = Gravador {
                recuperada: true,
                cita_a_substituida: cita,
                autorizadas: std::sync::atomic::AtomicU64::new(1),
                ..Gravador::novo(&[(Status::Autorizada, 200, "")])
                    .com_eventos(vec![resposta(Status::Ok, "")])
            };
            let texto = "valor corrigido de 10 para 12";
            let e = motor
                .substituir_com(&gravador, &config, &original, "99", texto, &pedido)
                .unwrap_err()
                .to_string();
            assert!(e.contains("esta cancelada"), "{e}");
            let notas = motor.notas_emitidas().unwrap();
            let nota = notas.iter().find(|n| n.chave == original).unwrap();
            assert_eq!(nota.situacao, situacao, "cita: {cita}");
        }
    }

    #[async_trait::async_trait]
    impl Emissor for Gravador {
        fn ambiente(&self) -> u8 {
            2
        }

        async fn emitir(&self, dps: &rustnf::nfse::Dps) -> Resultado {
            self.recebidas.lock().unwrap().push((
                dps.serie.as_str().to_owned(),
                dps.numero.as_str().to_owned(),
                dps.emissao.clone(),
                dps.competencia.clone(),
            ));
            self.prestadores
                .lock()
                .unwrap()
                .push(format!("{:?} {:?}", dps.prestador, dps.valores.municipal));
            self.substituidas.lock().unwrap().push(
                dps.substituicao
                    .as_ref()
                    .map(|s| s.chave.clone())
                    .unwrap_or_default(),
            );
            if let Some(p) = &self.prende_o_pendente {
                std::fs::remove_file(p).unwrap();
                std::fs::create_dir(p).unwrap();
            }
            let (status, http, detalhe) = self.fila.lock().unwrap().pop().expect("fila vazia");
            let autorizada = status == Status::Autorizada;
            let n = if autorizada {
                self.autorizadas
                    .fetch_add(1, std::sync::atomic::Ordering::SeqCst)
            } else {
                0
            };
            let mut xml = nfse_numero(22 + n);
            if let Some(s) = dps
                .substituicao
                .as_ref()
                .filter(|_| self.cita_a_substituida)
            {
                let subst = format!("<subst><chSubstda>{}</chSubstda></subst></infDPS>", s.chave);
                xml = xml.replace("</infDPS>", &subst);
            }
            let nfse = rustnf::nfse::leitura::ler_nfse(&xml).unwrap();
            Resultado {
                status,
                frase: format!("resposta de teste {status:?}"),
                chave: if autorizada {
                    nfse.chave.clone()
                } else {
                    String::new()
                },
                id_dps: String::new(),
                nfse: autorizada.then_some(nfse),
                xml_assinado: String::new(),
                xml_retorno: if autorizada { xml } else { String::new() },
                erros: Vec::new(),
                alertas: Vec::new(),
                http,
                recuperada: self.recuperada,
                corpo: None,
                detalhe: detalhe.to_owned(),
            }
        }

        async fn consultar(&self, _chave: &str) -> Resultado {
            unreachable!("os testes nao consultam")
        }

        async fn cancelar(&self, _chave: &str, _motivo: &str, _justificativa: &str) -> Resultado {
            self.evento()
        }

        async fn cancelada(&self, _chave: &str) -> Resultado {
            self.evento()
        }

        async fn consultar_dps(&self, _id_dps: &str, _com_nota: bool) -> Resultado {
            unreachable!("os testes nao consultam a DPS")
        }

        async fn consultar_evento(&self, _chave: &str, _tipo: &str, _sequencia: u32) -> Resultado {
            unreachable!("os testes nao consultam evento")
        }

        async fn registrar_evento(
            &self,
            _tipo: &str,
            _chave: &str,
            _motivo: &str,
            _justificativa: &str,
        ) -> Resultado {
            unreachable!("os testes nao registram evento")
        }
    }

    fn com_empresa(nome: &str) -> (Pasta, Arc<Motor>, Config) {
        let pasta = Pasta::nova(nome);
        let motor = Motor::novo(pasta.texto());
        motor
            .salvar_empresa(Empresa {
                cnpj: "11222333000181".into(),
                nome: "EMPRESA TESTE".into(),
                inscricao_municipal: String::new(),
                municipio: "3550308".into(),
                op_simples: 2,
                regime_apuracao: 0,
                tributos: Tributos::default(),
                aliquota_iss: String::new(),
                producao: false,
                serie: String::new(),
                proximo_numero: 1,
            })
            .unwrap();
        let config = motor.config().unwrap();
        (pasta, motor, config)
    }

    fn servico() -> PedidoServico {
        PedidoServico {
            tomador_documento: String::new(),
            tomador_nome: String::new(),
            codigo_servico: "140101".into(),
            descricao: "Revisao".into(),
            valor: "10,00".into(),
            iss_retido: false,
        }
    }

    /// A DPS que o pedido vira, com as conferencias da biblioteca (as regras do Anexo I que nao dependem da Sefin).
    fn dps_do(motor: &Motor, pedido: &PedidoServico) -> Result<String, String> {
        let config = motor.config().unwrap();
        let mut v = motor.montar(&config, pedido).map_err(|e| e.to_string())?;
        v["serie"] = Value::from("1");
        v["numero"] = Value::from(1);
        v["emissao"] = Value::from(rustnf::nfse::base::agora_com_folga(60));
        rustnf_app::config::aplicar_emitente(&mut v, &config.emitente);
        let dps = serde_json::from_value::<rustnf::nfse::Dps>(v).map_err(|e| e.to_string())?;
        rustnf::nfse::montar(&dps).map_err(|e| e.to_string())
    }

    fn empresa_do_simples(motor: &Motor) -> Empresa {
        Empresa {
            op_simples: 3,
            regime_apuracao: 1,
            tributos: Tributos {
                simples: "4,5".into(),
                ..Tributos::default()
            },
            ..motor.empresa().unwrap()
        }
    }

    #[test]
    fn me_e_nao_optante_emitem_com_o_que_a_sefin_exige() {
        let (_p, motor, _) = com_empresa("regimes");
        // o MEI segue sem informar nada
        assert_eq!(motor.falta_na_empresa().unwrap(), None);
        let xml = dps_do(&motor, &servico()).unwrap();
        assert!(xml.contains("<indTotTrib>0</indTotTrib>"), "{xml}");
        assert!(!xml.contains("regApTribSN"), "{xml}");

        // ME/EPP: sem o regime de apuracao ou o percentual nao grava; com eles, vao na nota
        let me = empresa_do_simples(&motor);
        for falta in [
            Empresa {
                regime_apuracao: 0,
                ..me.clone()
            },
            Empresa {
                tributos: Tributos::default(),
                ..me.clone()
            },
            Empresa {
                tributos: Tributos {
                    simples: "100".into(),
                    ..Tributos::default()
                },
                ..me.clone()
            },
        ] {
            assert!(motor.salvar_empresa(falta).is_err());
        }
        assert_eq!(motor.empresa().unwrap().op_simples, 2);
        motor.salvar_empresa(me.clone()).unwrap();
        assert_eq!(motor.falta_na_empresa().unwrap(), None);
        let lida = motor.empresa().unwrap();
        assert_eq!((lida.regime_apuracao, lida.tributos), (1, me.tributos));
        let xml = dps_do(&motor, &servico()).unwrap();
        assert!(xml.contains("<regApTribSN>1</regApTribSN>"), "{xml}");
        assert!(xml.contains("<pTotTribSN>4.50</pTotTribSN>"), "{xml}");

        // nao optante: um percentual por esfera basta, e o regime de apuracao do ME/EPP sai (E0162)
        let nao_optante = Empresa {
            op_simples: 1,
            ..motor.empresa().unwrap()
        };
        assert!(motor.salvar_empresa(nao_optante.clone()).is_err());
        motor
            .salvar_empresa(Empresa {
                tributos: Tributos {
                    federal: "13,45".into(),
                    ..Tributos::default()
                },
                ..nao_optante
            })
            .unwrap();
        assert_eq!(motor.empresa().unwrap().regime_apuracao, 0);
        let xml = dps_do(&motor, &servico()).unwrap();
        assert!(xml.contains("<pTotTribFed>13.45</pTotTribFed>"), "{xml}");
        assert!(!xml.contains("regApTribSN"), "{xml}");
    }

    #[test]
    fn me_configurado_antes_destes_campos_sabe_o_que_falta() {
        let (_p, motor, mut config) = com_empresa("me-antigo");
        config.emitente.op_simples = 3;
        config.salvar(&motor.caminho_config()).unwrap();
        let falta = motor.falta_na_empresa().unwrap().unwrap();
        assert!(falta.contains("Simples Nacional apura"), "{falta}");
        // a emissao para antes da Sefin (a fila do emissor esta vazia) e nao congela nada
        let e = motor
            .emitir_com(&Gravador::novo(&[]), &config, &servico())
            .unwrap_err();
        assert!(e.to_string().contains("Sua empresa"), "{e}");
        assert!(motor.pendente().unwrap().is_none());
        // percentuais ilegiveis: a tela abre vazia para preencher, e a falta aparece
        std::fs::write(motor.pasta.join(ARQUIVO_TRIBUTOS), "{").unwrap();
        config.emitente.regime_apuracao = 1;
        config.salvar(&motor.caminho_config()).unwrap();
        assert_eq!(motor.empresa().unwrap().tributos, Tributos::default());
        let falta = motor.falta_na_empresa().unwrap().unwrap();
        assert!(falta.contains("ilegiveis"), "{falta}");
    }

    #[test]
    fn iss_retido_vai_na_nota_e_exige_o_que_a_sefin_exige() {
        let (_p, motor, _) = com_empresa("retido");
        let retido = PedidoServico {
            tomador_documento: "529.982.247-25".into(),
            tomador_nome: "CLIENTE".into(),
            iss_retido: true,
            ..servico()
        };
        // MEI nao tem retencao (E0583)
        assert!(dps_do(&motor, &retido).unwrap_err().contains("E0583"));
        motor.salvar_empresa(empresa_do_simples(&motor)).unwrap();
        // ME/EPP pelo Simples: a aliquota e' obrigatoria com retencao (E0621)
        assert!(dps_do(&motor, &retido).unwrap_err().contains("aliquota"));
        assert!(motor
            .salvar_empresa(Empresa {
                aliquota_iss: "5,01".into(),
                ..motor.empresa().unwrap()
            })
            .is_err());
        motor
            .salvar_empresa(Empresa {
                aliquota_iss: "2,5".into(),
                ..motor.empresa().unwrap()
            })
            .unwrap();
        let xml = dps_do(&motor, &retido).unwrap();
        assert!(xml.contains("<tpRetISSQN>2</tpRetISSQN>"), "{xml}");
        assert!(xml.contains("<pAliq>2.50</pAliq>"), "{xml}");
        // sem documento do cliente ninguem retem
        let sem_cliente = PedidoServico {
            tomador_documento: String::new(),
            ..retido.clone()
        };
        assert!(dps_do(&motor, &sem_cliente).unwrap_err().contains("CNPJ"));
        // sem retencao a aliquota do ME/EPP nao vai (E0625)
        let xml = dps_do(&motor, &servico()).unwrap();
        assert!(xml.contains("<tpRetISSQN>1</tpRetISSQN>"), "{xml}");
        assert!(!xml.contains("pAliq"), "{xml}");

        // sem resposta, a retencao volta com a pendente
        let config = motor.config().unwrap();
        let gravador = Gravador::novo(&[(Status::Pendente, 0, "x"), (Status::Pendente, 0, "x")]);
        motor.emitir_com(&gravador, &config, &retido).unwrap_err();
        assert!(motor.pendente().unwrap().unwrap().pedido.iss_retido);
        // o que muda em Sua empresa com a nota pendente nao entra no reenvio: o pedido dela ja leva o emitente
        let (congelado, _, _) = motor.ler_pendente(&config).unwrap().unwrap();
        assert_eq!(congelado["valores"]["municipal"]["aliquota"], "2.50");
        assert_eq!(congelado["prestador"]["apuracao_sn"], 1);
        motor.desistir_pendente().unwrap();
        motor
            .emitir_com(&gravador, &config, &servico())
            .unwrap_err();
        assert!(!motor.pendente().unwrap().unwrap().pedido.iss_retido);
    }

    #[test]
    fn o_reenvio_e_a_mesma_nota_mesmo_com_sua_empresa_mudada() {
        let (_p, motor, _) = com_empresa("reenvio-igual");
        motor.salvar_empresa(empresa_do_simples(&motor)).unwrap();
        let gravador = Gravador::novo(&[(Status::Pendente, 0, "x"), (Status::Autorizada, 201, "")]);
        let config = motor.config().unwrap();
        motor
            .emitir_com(&gravador, &config, &servico())
            .unwrap_err();
        // o que estava vazio no primeiro envio tambem nao entra
        motor
            .salvar_empresa(Empresa {
                inscricao_municipal: "12345".into(),
                regime_apuracao: 3,
                aliquota_iss: "4".into(),
                nome: "OUTRO NOME".into(),
                ..motor.empresa().unwrap()
            })
            .unwrap();
        let config = motor.config().unwrap();
        motor.reenviar_com(&gravador, &config).unwrap();
        let enviados = gravador.prestadores.lock().unwrap();
        assert_eq!(enviados.len(), 2);
        assert_eq!(enviados[0], enviados[1]);
    }

    #[test]
    fn a_tela_le_o_proximo_numero_de_cada_ambiente_e_serie() {
        let (_p, motor, _) = com_empresa("numero-por-ambiente");
        motor
            .salvar_empresa(Empresa {
                proximo_numero: 30,
                ..motor.empresa().unwrap()
            })
            .unwrap();
        let em = |cnpj: &str, producao, serie: &str| {
            motor
                .proximo_numero_em(cnpj.into(), producao, serie.into())
                .unwrap()
        };
        assert_eq!(em("", false, "1"), 30);
        assert_eq!(em("", true, "1"), 1);
        assert_eq!(em("", false, "2"), 1);
        // serie vazia e' a 1, como na gravacao
        assert_eq!(em("", false, ""), 30);
        assert_eq!(em("11222333000181", false, "1"), 30);
        // a outra empresa tem a numeracao dela, antes e depois de haver nota das duas no aparelho
        let outra = "12ABC34501DE35";
        let gravador = Gravador::novo(&[(Status::Autorizada, 200, "")]);
        let config = motor.config().unwrap();
        motor.emitir_com(&gravador, &config, &servico()).unwrap();
        assert_eq!(em(outra, false, "1"), 1);
        motor
            .salvar_empresa(Empresa {
                cnpj: outra.into(),
                proximo_numero: 7,
                ..motor.empresa().unwrap()
            })
            .unwrap();
        assert_eq!(em(outra, false, "1"), 7);
        assert_eq!(em("11222333000181", false, "1"), 31);
        // ler nao troca o ambiente configurado
        assert!(!motor.empresa().unwrap().producao);
    }

    fn situacao(motor: &Motor, chave: &str) -> String {
        motor
            .notas_emitidas()
            .unwrap()
            .into_iter()
            .find(|n| n.chave == chave)
            .map(|n| n.situacao)
            .unwrap_or_default()
    }

    /// A Sefin recusou e nao respondeu se a nota ja' estava cancelada: o aplicativo manda conferir, em vez de so' mostrar a recusa.
    #[test]
    fn a_recusa_do_cancelamento_sem_conferencia_manda_conferir() {
        for (conferencia, manda) in [(Status::Indisponivel, true), (Status::NaoEncontrada, false)] {
            let (_p, motor, config) = com_empresa("cancelar-sem-conferir");
            let gravador = Gravador::novo(&[(Status::Autorizada, 200, "")]).com_eventos(vec![
                resposta(Status::Rejeitada, ""),
                resposta(conferencia, ""),
            ]);
            let nota = motor.emitir_com(&gravador, &config, &servico()).unwrap();
            let e = motor
                .cancelar_com(
                    &gravador,
                    &config,
                    &nota.chave,
                    "1",
                    "emitida com valor errado",
                )
                .unwrap_err()
                .to_string();
            assert!(e.contains("Rejeitada"), "{e}");
            assert_eq!(e.contains(AVISO_CANCELAMENTO), manda, "{e}");
        }
    }

    #[test]
    fn cancelar_marca_a_nota_e_nao_cancela_duas_vezes() {
        let (_p, motor, config) = com_empresa("cancelar");
        let gravador = Gravador::novo(&[(Status::Autorizada, 200, "")])
            .com_eventos(vec![resposta(Status::Registrado, "")]);
        let nota = motor.emitir_com(&gravador, &config, &servico()).unwrap();
        let frase = motor
            .cancelar_com(
                &gravador,
                &config,
                &nota.chave,
                "1",
                "  emitida   com valor errado ",
            )
            .unwrap();
        assert!(frase.contains("Registrado"), "{frase}");
        assert_eq!(situacao(&motor, &nota.chave), "cancelada");
        // a cancelada nao se cancela de novo nem se substitui: recusa antes de ir a Sefin (a fila de eventos esta
        // vazia: se chamasse, o gravador entraria em panico)
        let e = motor
            .cancelar_com(
                &gravador,
                &config,
                &nota.chave,
                "1",
                "emitida com valor errado",
            )
            .unwrap_err();
        assert!(e.to_string().contains("ja esta cancelada"), "{e}");
        let e = motor
            .substituir_com(&gravador, &config, &nota.chave, "99", "", &servico())
            .unwrap_err();
        assert!(e.to_string().contains("ja esta cancelada"), "{e}");
        assert!(motor
            .cancelar_com(
                &gravador,
                &config,
                "1".repeat(50).as_str(),
                "1",
                "x".repeat(20).as_str()
            )
            .unwrap_err()
            .to_string()
            .contains("nao encontrada"));
    }

    #[test]
    fn a_mensal_feita_em_teste_volta_a_dever_na_producao_e_a_cancelada_tambem() {
        let (_p, motor, config) = com_empresa("mensal-ambiente");
        motor
            .salvar_mensal(
                String::new(),
                "ana".into(),
                String::new(),
                "Ana Souza".into(),
                "140101".into(),
                "Revisao".into(),
                "10,00".into(),
                1,
                Some(false),
            )
            .unwrap();
        let feita = || motor.mensais().unwrap()[0].feita;
        let gravador = Gravador::novo(&[(Status::Autorizada, 200, "")])
            .com_eventos(vec![resposta(Status::Registrado, "")]);
        let nota = motor.emitir_com(&gravador, &config, &servico()).unwrap();
        motor
            .marcar_mensal_feita("ana".into(), nota.chave.clone())
            .unwrap();
        assert!(feita());
        let trocar = |producao| {
            let e = motor.empresa().unwrap();
            let proximo_numero = motor
                .proximo_numero_em(String::new(), producao, e.serie.clone())
                .unwrap();
            motor
                .salvar_empresa(Empresa {
                    producao,
                    proximo_numero,
                    ..e
                })
                .unwrap();
        };
        trocar(true);
        assert!(
            !feita(),
            "a nota de teste nao vale: a do mes ainda nao saiu"
        );
        trocar(false);
        assert!(feita());
        motor
            .cancelar_com(
                &gravador,
                &config,
                &nota.chave,
                "1",
                "emitida com valor errado",
            )
            .unwrap();
        assert!(!feita(), "cancelada, a do mes volta a dever");
    }

    #[test]
    fn cancelamento_sem_resposta_pede_para_conferir_e_a_conferencia_atualiza() {
        let (_p, motor, config) = com_empresa("conferir");
        let gravador = Gravador::novo(&[(Status::Autorizada, 200, "")]).com_eventos(vec![
            resposta(Status::Pendente, ""),
            resposta(Status::NaoEncontrada, ""),
            resposta(Status::Ok, ""),
        ]);
        let nota = motor.emitir_com(&gravador, &config, &servico()).unwrap();
        let e = motor
            .cancelar_com(
                &gravador,
                &config,
                &nota.chave,
                "2",
                "servico nao foi feito",
            )
            .unwrap_err();
        assert!(e.to_string().contains("Conferir o cancelamento"), "{e}");
        assert_eq!(situacao(&motor, &nota.chave), "autorizada");
        // a Sefin ainda nao tem o cancelamento: a nota segue valendo
        assert!(!motor
            .conferir_cancelamento_com(&gravador, &config, &nota.chave)
            .unwrap());
        assert_eq!(situacao(&motor, &nota.chave), "autorizada");
        // agora tem: a lista atualiza
        assert!(motor
            .conferir_cancelamento_com(&gravador, &config, &nota.chave)
            .unwrap());
        assert_eq!(situacao(&motor, &nota.chave), "cancelada");
    }

    /// A empresa no municipio da nota de exemplo (Boa Vista): a substituta tem de ser do mesmo (E0042).
    fn com_empresa_da_nota(nome: &str) -> (Pasta, Arc<Motor>, Config) {
        let (pasta, motor, _) = com_empresa(nome);
        motor
            .salvar_empresa(Empresa {
                municipio: "1400159".into(),
                ..motor.empresa().unwrap()
            })
            .unwrap();
        let config = motor.config().unwrap();
        (pasta, motor, config)
    }

    #[test]
    fn substituta_leva_a_chave_e_a_antiga_sai_das_que_valem() {
        let (_p, motor, config) = com_empresa_da_nota("substituir");
        let gravador = Gravador::novo(&[
            (Status::Autorizada, 200, ""),
            (Status::Pendente, 0, "tempo esgotado"),
            (Status::Autorizada, 200, ""),
        ]);
        let antiga = motor.emitir_com(&gravador, &config, &servico()).unwrap();
        // o formulario da substituta comeca com os dados da antiga
        let p = motor.pedido_da_nota(antiga.chave.clone()).unwrap();
        assert!(
            !p.codigo_servico.is_empty() && !p.valor.contains('.'),
            "{p:?}"
        );
        // MEI (E0061): valor ou cliente diferente da original e' recusado ANTES de ir a Sefin (a fila nao anda)
        for errado in [
            PedidoServico {
                valor: "999,99".into(),
                ..p.clone()
            },
            PedidoServico {
                tomador_documento: "11222333000181".into(),
                ..p.clone()
            },
        ] {
            let e = motor
                .substituir_com(&gravador, &config, &antiga.chave, "99", "", &errado)
                .unwrap_err();
            assert!(e.to_string().contains("E0061"), "{e}");
        }
        assert_eq!(gravador.substituidas.lock().unwrap().len(), 1);
        assert!(cpf_valido(p.tomador_documento.clone()), "{p:?}");
        // a descricao corrigida passa; a competencia e' a da original, nao a de hoje
        let pedido = PedidoServico {
            descricao: "Revisao corrigida".into(),
            ..p.clone()
        };
        let original = rustnf::nfse::leitura::ler_nfse(
            &std::fs::read_to_string(motor.xml_da_nota(antiga.chave.clone()).unwrap()).unwrap(),
        )
        .unwrap();
        // sem resposta: fica pendente COM a substituicao, e o reenvio a leva de novo
        let e = motor
            .substituir_com(
                &gravador,
                &config,
                &antiga.chave,
                "99",
                "valor   corrigido de 10 para 12",
                &pedido,
            )
            .unwrap_err();
        assert!(e.to_string().contains("Tentar de novo"), "{e}");
        assert_eq!(situacao(&motor, &antiga.chave), "autorizada");
        let nova = motor.reenviar_com(&gravador, &config).unwrap();
        assert_ne!(nova.chave, antiga.chave);
        let subst = gravador.substituidas.lock().unwrap().clone();
        assert_eq!(
            subst,
            ["".to_string(), antiga.chave.clone(), antiga.chave.clone()]
        );
        assert_eq!(situacao(&motor, &antiga.chave), "substituida");
        let competencias: Vec<Option<String>> = gravador
            .recebidas
            .lock()
            .unwrap()
            .iter()
            .map(|r| r.3.clone())
            .collect();
        assert_eq!(
            competencias[1].as_deref(),
            Some(&original.competencia[..10])
        );
        assert_eq!(competencias[2], competencias[1]);
        assert_eq!(situacao(&motor, &nova.chave), "autorizada");
    }

    #[test]
    fn competencia_e_o_dia_da_emissao_no_municipio_nao_o_do_relogio_local() {
        let (_p, motor, config) = com_empresa("competencia");
        let gravador = Gravador::novo(&[(Status::Autorizada, 200, "")]);
        motor.emitir_com(&gravador, &config, &servico()).unwrap();
        let (_, _, emissao, competencia) = gravador.recebidas.lock().unwrap()[0].clone();
        let emissao = emissao.unwrap();
        assert!(emissao.ends_with("-03:00"), "{emissao}");
        assert_eq!(competencia.as_deref(), Some(&emissao[..10]));
    }

    #[test]
    fn pacote_do_mes_grava_o_zip_da_competencia_e_recusa_mes_vazio() {
        let (_p, motor, config) = com_empresa("pacote");
        let gravador = Gravador::novo(&[(Status::Autorizada, 200, "")]);
        let nota = motor.emitir_com(&gravador, &config, &servico()).unwrap();
        let xml = std::fs::read_to_string(motor.xml_da_nota(nota.chave).unwrap()).unwrap();
        let mes: String = rustnf::nfse::leitura::ler_nfse(&xml)
            .unwrap()
            .competencia
            .chars()
            .take(7)
            .collect();
        let p = motor.pacote_do_mes(mes.clone()).unwrap();
        assert!(
            p.caminho.ends_with(&format!("notas-{mes}.zip")),
            "{}",
            p.caminho
        );
        let bytes = std::fs::read(&p.caminho).unwrap();
        assert_eq!(&bytes[..2], b"PK");
        assert!(p.resumo.contains("1 nota"), "{}", p.resumo);
        let e = motor.pacote_do_mes("2001-01".into()).unwrap_err();
        assert!(e.to_string().contains("nenhuma nota"), "{e}");
        assert!(!e.to_string().contains("sem resposta"), "{e}");
        // a que ficou sem resposta pode ter saido: no resumo e no mes sem nota
        motor
            .notas(&config)
            .unwrap()
            .anotar_sem_resposta(&rustnf_app::notas::SemResposta {
                serie: "1".into(),
                numero: 90,
                ambiente: 2,
                enviada_em: chrono::Utc::now().timestamp(),
                ..rustnf_app::notas::SemResposta::default()
            })
            .unwrap();
        let p = motor.pacote_do_mes(mes).unwrap();
        assert!(
            p.avisos.iter().any(|a| a.contains("sem resposta da Sefin")),
            "{:?}",
            p.avisos
        );
        let e = motor.pacote_do_mes("2001-01".into()).unwrap_err();
        assert!(e.to_string().contains("sem resposta da Sefin"), "{e}");
        assert!(motor.pacote_do_mes("2001-13".into()).is_err());
    }

    #[test]
    fn limite_do_mei_para_a_tela() {
        let f = |total| rustnf_app::mei::Faturamento {
            total,
            notas: 3,
            ..Default::default()
        };
        let l = limite_mei_de(2026, &f(6_480_000), None);
        assert_eq!(
            (
                l.faturado.as_str(),
                l.teto.as_str(),
                l.falta.as_str(),
                l.percentual,
                l.faixa.as_str()
            ),
            ("64.800,00", "81.000,00", "16.200,00", 80, "perto")
        );
        assert_eq!(l.mensal_abertura, "6.750,00");
        let l = limite_mei_de(2026, &f(9_720_001), None);
        assert_eq!(
            (l.falta.as_str(), l.faixa.as_str()),
            ("0,00", "muito_acima")
        );
        let l = limite_mei_de(2027, &f(5), None);
        assert_eq!(
            (l.teto.as_str(), l.faturado.as_str(), l.faixa.as_str()),
            ("110.000,00", "0,05", "folga")
        );
        // sem notas o motor responde com zero
        let (_p, motor, _) = com_empresa("limite");
        let l = motor.limite_mei().unwrap();
        assert_eq!((l.faturado.as_str(), l.notas, l.percentual), ("0,00", 0, 0));
        // aberto em outubro de 2026: tres meses de teto, e nao o ano inteiro
        let l = limite_mei_de(2026, &f(2_100_000), Some(10));
        assert_eq!(
            (l.teto.as_str(), l.faixa.as_str(), l.abriu_em),
            ("20.250,00", "acima", 10)
        );
        motor.definir_abertura_do_mei(12).unwrap();
        let l = motor.limite_mei().unwrap();
        assert_eq!((l.abriu_em, l.teto == l.mensal_abertura), (12, true));
        motor.definir_abertura_do_mei(0).unwrap();
        assert_eq!(motor.limite_mei().unwrap().abriu_em, 0);
        assert!(motor.definir_abertura_do_mei(13).is_err());
    }

    #[test]
    fn motivos_e_limites_sao_os_da_biblioteca() {
        let c: Vec<String> = motivos_cancelamento()
            .into_iter()
            .map(|m| m.codigo)
            .collect();
        assert_eq!(c, ["1", "2", "9"]);
        let s: Vec<String> = motivos_substituicao()
            .into_iter()
            .map(|m| m.codigo)
            .collect();
        assert_eq!(s, ["01", "02", "03", "04", "05", "99"]);
        assert_eq!((justificativa_minimo(), justificativa_maximo()), (15, 255));
        assert_eq!(justificativa_normal("  a   b \n c "), "a b c");
    }

    #[test]
    fn sem_resposta_congela_e_o_reenvio_usa_o_mesmo_pedido() {
        let (_p, motor, config) = com_empresa("pendente");
        let gravador = Gravador::novo(&[
            (Status::Pendente, 0, "tempo esgotado"),
            (Status::Indisponivel, 503, "E1217"),
            (Status::Autorizada, 200, ""),
        ]);
        let erro = motor
            .emitir_com(&gravador, &config, &servico())
            .unwrap_err();
        assert!(erro.to_string().contains("Tentar de novo"), "{erro}");
        let p = motor.pendente().unwrap().expect("a nota ficou pendente");
        assert_eq!((p.serie.as_str(), p.numero_dps), ("1", 1));
        assert_eq!(p.pedido.valor, "10,00");
        assert!(p.motivo.contains("Pendente"), "{}", p.motivo);
        assert!(!p.emissao.is_empty());

        // com a pendente, outra nota e' recusada antes de abrir o certificado
        let recusa = motor.emitir("qualquer".into(), servico()).unwrap_err();
        assert!(recusa.to_string().contains("sem confirmacao"), "{recusa}");

        // a Sefin parada mantem a pendente; o reenvio seguinte autoriza e a tira
        assert!(motor.reenviar_com(&gravador, &config).is_err());
        assert!(motor.pendente().unwrap().is_some());
        let e = motor.reenviar_com(&gravador, &config).unwrap();
        assert_eq!(e.situacao, "autorizada");
        assert!(motor.pendente().unwrap().is_none());

        // as tres tentativas levaram o MESMO pedido: serie, numero, dhEmi e competencia
        let recebidas = gravador.recebidas.lock().unwrap();
        assert_eq!(recebidas.len(), 3);
        assert!(
            recebidas.iter().all(|r| r == &recebidas[0]),
            "{recebidas:?}"
        );
        assert_eq!(recebidas[0].2.as_deref(), Some(p.emissao.as_str()));

        // o numero foi gasto; a nota esta na lista, com PDF e XML
        assert_eq!(motor.empresa().unwrap().proximo_numero, 2);
        let lista = motor.notas_emitidas().unwrap();
        assert_eq!(lista.len(), 1);
        assert_eq!(lista[0].chave, e.chave);
        assert_eq!(lista[0].situacao, "autorizada");
        assert_eq!(lista[0].data.len(), 10);
        let pdf = std::fs::read(motor.danfse(e.chave.clone()).unwrap()).unwrap();
        assert!(pdf.starts_with(b"%PDF"));
        let xml = std::fs::read_to_string(motor.xml_da_nota(e.chave.clone()).unwrap()).unwrap();
        assert!(xml.contains(&e.chave));
        assert!(motor.danfse("0".repeat(50)).is_err());
    }

    /// Sem HTTP nao e' sempre falta de internet: o relogio errado do aparelho tambem recusa a conexao.
    #[test]
    fn a_conexao_segura_recusada_nao_manda_conferir_a_internet() {
        let (_p, motor, config) = com_empresa("tls");
        let gravador = Gravador::novo(&[
            (Status::Pendente, 0, "TLS: certificate is not yet valid"),
            (Status::Pendente, 0, "rede: recusada"),
        ]);
        let e = motor
            .emitir_com(&gravador, &config, &servico())
            .unwrap_err();
        let e = e.to_string();
        assert!(
            e.contains("a data e a hora") && !e.contains("internet"),
            "{e}"
        );
        assert!(e.contains("Tentar de novo"), "{e}");
        let e = motor.reenviar_com(&gravador, &config).unwrap_err();
        assert!(e.to_string().contains("confira a internet"), "{e}");
    }

    #[test]
    fn rejeitada_tira_a_pendente_sem_gastar_o_numero() {
        let (_p, motor, config) = com_empresa("rejeitada");
        let gravador = Gravador::novo(&[(Status::Pendente, 0, "x"), (Status::Rejeitada, 400, "")]);
        assert!(motor.emitir_com(&gravador, &config, &servico()).is_err());
        assert!(motor.pendente().unwrap().is_some());
        let erro = motor.reenviar_com(&gravador, &config).unwrap_err();
        assert!(!erro.to_string().contains("Tentar de novo"), "{erro}");
        assert!(motor.pendente().unwrap().is_none());
        assert_eq!(motor.empresa().unwrap().proximo_numero, 1);
        assert!(motor.notas_emitidas().unwrap().is_empty());
    }

    /// O app encerrado com a nota no ar. Quem le a pasta DURANTE o envio ja' acha a pendente.
    #[test]
    fn a_nota_fica_guardada_antes_de_sair() {
        struct Espiao<'a>(&'a Motor, Gravador, std::sync::Mutex<Vec<String>>);
        #[async_trait::async_trait]
        impl Emissor for Espiao<'_> {
            fn ambiente(&self) -> u8 {
                2
            }
            async fn emitir(&self, dps: &rustnf::nfse::Dps) -> Resultado {
                let p = self.0.pendente().unwrap().expect("guardada antes do envio");
                self.2.lock().unwrap().push(p.motivo);
                self.1.emitir(dps).await
            }
            async fn consultar(&self, _: &str) -> Resultado {
                unreachable!()
            }
            async fn cancelar(&self, _: &str, _: &str, _: &str) -> Resultado {
                unreachable!()
            }
            async fn cancelada(&self, _: &str) -> Resultado {
                unreachable!()
            }
            async fn consultar_dps(&self, _: &str, _: bool) -> Resultado {
                unreachable!()
            }
            async fn consultar_evento(&self, _: &str, _: &str, _: u32) -> Resultado {
                unreachable!()
            }
            async fn registrar_evento(&self, _: &str, _: &str, _: &str, _: &str) -> Resultado {
                unreachable!()
            }
        }
        let (_p, motor, config) = com_empresa("no-ar");
        let espiao = Espiao(
            &motor,
            Gravador::novo(&[(Status::Autorizada, 200, "")]),
            std::sync::Mutex::default(),
        );
        motor.emitir_com(&espiao, &config, &servico()).unwrap();
        assert!(espiao.2.lock().unwrap()[0].contains("fechado durante o envio"));
        assert!(motor.pendente().unwrap().is_none());
        // sem onde guardar, nada sai
        std::fs::create_dir_all(motor.caminho_pendente(&config).unwrap().join("x")).unwrap();
        let espiao = Espiao(&motor, Gravador::novo(&[]), std::sync::Mutex::default());
        assert!(motor.emitir_com(&espiao, &config, &servico()).is_err());
        assert!(espiao.2.lock().unwrap().is_empty());
    }

    /// Cada empresa do aparelho com as notas, o limite do MEI e a numeracao dela.
    #[test]
    fn trocar_de_empresa_nao_mistura_as_notas() {
        let (_p, motor, config) = com_empresa_da_nota("duas-empresas");
        let gravador = Gravador::novo(&[
            (Status::Autorizada, 200, ""),
            (Status::Pendente, 0, "tempo esgotado"),
        ]);
        motor.emitir_com(&gravador, &config, &servico()).unwrap();
        let da_a = motor.empresa().unwrap();
        assert_eq!(
            (motor.notas_emitidas().unwrap().len(), da_a.proximo_numero),
            (1, 2)
        );
        // a tela le o numero da outra empresa ao trocar o CNPJ
        let b = Empresa {
            cnpj: "11222333000262".into(),
            proximo_numero: motor
                .proximo_numero_em("11222333000262".into(), false, "1".into())
                .unwrap(),
            ..da_a.clone()
        };
        motor.salvar_empresa(b).unwrap();
        assert!(motor.notas_emitidas().unwrap().is_empty());
        assert_eq!(motor.empresa().unwrap().proximo_numero, 1);
        // de volta a A, as notas e o numero dela
        motor.salvar_empresa(da_a.clone()).unwrap();
        assert_eq!(motor.notas_emitidas().unwrap().len(), 1);
        assert_eq!(motor.empresa().unwrap().proximo_numero, 2);
        // com uma nota sem resposta, a empresa nao troca: ela seria reenviada com o certificado da outra
        let config = motor.config().unwrap();
        assert!(motor.emitir_com(&gravador, &config, &servico()).is_err());
        let e = motor
            .salvar_empresa(Empresa {
                cnpj: "11222333000262".into(),
                ..da_a
            })
            .unwrap_err();
        assert!(e.to_string().contains("sem confirmacao"), "{e}");
        assert_eq!(motor.empresa().unwrap().cnpj, "11222333000181");
        // nem com o aparelho ja' no outro ambiente: ela apareceria para a outra empresa na volta
        let da_a = motor.empresa().unwrap();
        motor
            .salvar_empresa(Empresa {
                producao: true,
                proximo_numero: motor
                    .proximo_numero_em(String::new(), true, "1".into())
                    .unwrap(),
                ..da_a.clone()
            })
            .unwrap();
        for producao in [true, false] {
            let e = motor
                .salvar_empresa(Empresa {
                    cnpj: "11222333000262".into(),
                    producao,
                    ..da_a.clone()
                })
                .unwrap_err();
            assert!(e.to_string().contains("ambiente de teste"), "{e}");
        }
        assert_eq!(motor.empresa().unwrap().cnpj, "11222333000181");
    }

    /// A lista que some se refaz sozinha no aparelho, e a nota substituida nao pode voltar a valer: contaria duas vezes no
    /// limite do MEI.
    #[test]
    fn a_lista_refeita_nao_ressuscita_a_nota_substituida() {
        let (_p, motor, config) = com_empresa_da_nota("subst-lista-sumida");
        let gravador = Gravador {
            cita_a_substituida: true,
            ..Gravador::novo(&[(Status::Autorizada, 200, ""), (Status::Autorizada, 200, "")])
        };
        let original = motor
            .emitir_com(&gravador, &config, &servico())
            .unwrap()
            .chave;
        let pedido = motor.pedido_da_nota(original.clone()).unwrap();
        let texto = "valor corrigido de 10 para 12";
        motor
            .substituir_com(&gravador, &config, &original, "99", texto, &pedido)
            .unwrap();
        std::fs::remove_file(motor.pasta_notas(&config).unwrap().join("indice.json")).unwrap();
        let notas = motor.notas_emitidas().unwrap();
        assert_eq!(notas.len(), 2);
        let nota = notas.iter().find(|n| n.chave == original).unwrap();
        assert_eq!(nota.situacao, "substituida");
    }

    /// O CNPJ digitado errado e corrigido antes da primeira nota: o numero que veio do outro sistema continua, nos dois ambientes.
    #[test]
    fn corrigir_o_cnpj_antes_da_primeira_nota_nao_perde_o_numero() {
        let (_p, motor, _) = com_empresa("corrigir-cnpj");
        let certo = "11222333000262";
        let em = |cnpj: &str, producao| {
            motor
                .proximo_numero_em(cnpj.into(), producao, "1".into())
                .unwrap()
        };
        for (producao, proximo_numero) in [(true, 500), (false, 30)] {
            motor
                .salvar_empresa(Empresa {
                    producao,
                    proximo_numero,
                    ..motor.empresa().unwrap()
                })
                .unwrap();
        }
        assert_eq!((em(certo, true), em(certo, false)), (500, 30));
        motor
            .salvar_empresa(Empresa {
                cnpj: certo.into(),
                proximo_numero: em(certo, false),
                ..motor.empresa().unwrap()
            })
            .unwrap();
        assert_eq!((em("", true), em("", false)), (500, 30));
    }

    /// Troca o CNPJ como a tela faz: com o proximo numero lido para ele.
    fn trocar_o_cnpj(motor: &Motor, cnpj: &str) {
        let e = motor.empresa().unwrap();
        let proximo_numero = motor
            .proximo_numero_em(cnpj.into(), e.producao, e.serie.clone())
            .unwrap();
        motor
            .salvar_empresa(Empresa {
                cnpj: cnpj.into(),
                proximo_numero,
                ..e
            })
            .unwrap();
        assert_eq!(motor.empresa().unwrap().proximo_numero, proximo_numero);
    }

    /// As notas da empresa A com o CNPJ B configurado na mesma pasta: o aparelho que trocou de empresa na 0.62.3.
    fn duas_na_mesma_pasta(nome: &str) -> (Pasta, Arc<Motor>) {
        let (pasta, motor, config) = com_empresa_da_nota(nome);
        let gravador = Gravador::novo(&[(Status::Autorizada, 200, "")]);
        motor.emitir_com(&gravador, &config, &servico()).unwrap();
        let mut b = config;
        b.emitente.cnpj = "11222333000262".into();
        b.salvar(&motor.caminho_config()).unwrap();
        (pasta, motor)
    }

    /// Ate' a 0.62.3 as notas de duas empresas ficavam na mesma pasta: quem volta a' primeira segue vendo as dela, e a numeracao.
    #[test]
    fn as_notas_das_duas_empresas_da_versao_anterior_continuam_a_vista() {
        let (_p, motor) = duas_na_mesma_pasta("juntas-de-antes");
        let visto = || {
            let numero = motor.empresa().unwrap().proximo_numero;
            (motor.notas_emitidas().unwrap().len(), numero)
        };
        assert_eq!(visto(), (1, 2));
        trocar_o_cnpj(&motor, "11222333000181");
        assert_eq!(visto(), (1, 2));
        // uma terceira empresa comeca na pasta dela, e as duas de antes seguem com a de sempre
        trocar_o_cnpj(&motor, "12ABC34501DE35");
        assert_eq!(visto(), (0, 1));
        trocar_o_cnpj(&motor, "11222333000262");
        assert_eq!(visto(), (1, 2));
    }

    /// O CNPJ que nada emitiu se corrige com a numeracao dele, na pasta de sempre ou na propria, e nos dois ambientes.
    #[test]
    fn corrigir_o_cnpj_com_notas_de_outra_empresa_no_aparelho_leva_o_numero() {
        let (_p, motor) = duas_na_mesma_pasta("corrigir-com-outra");
        let numerar = |producao, proximo_numero| {
            motor
                .salvar_empresa(Empresa {
                    producao,
                    proximo_numero,
                    ..motor.empresa().unwrap()
                })
                .unwrap();
        };
        let em = |producao| {
            motor
                .proximo_numero_em(String::new(), producao, "1".into())
                .unwrap()
        };
        numerar(true, 500);
        trocar_o_cnpj(&motor, "12ABC34501DE35");
        assert_eq!((em(true), em(false)), (500, 2));
        // de volta a' que emitiu, e dela para uma nova, digitada errado: a pasta ja' e' a propria
        trocar_o_cnpj(&motor, "11222333000181");
        trocar_o_cnpj(&motor, "12ABC34502DE06");
        assert_eq!((em(true), em(false)), (1, 1));
        numerar(false, 30);
        numerar(true, 700);
        trocar_o_cnpj(&motor, "12ABC34503DE60");
        assert_eq!((em(true), em(false)), (700, 30));
        assert!(motor.notas_emitidas().unwrap().is_empty());
    }

    /// O pendente que nao se apaga nao toma o lugar do motivo: o que a pessoa le e' por que a nota nao saiu.
    #[test]
    fn o_pendente_que_nao_se_apaga_nao_esconde_o_motivo() {
        for detalhe in ["", CONEXAO_NAO_ABRIU] {
            let (_p, motor, config) = com_empresa_da_nota(&format!("motivo-{}", detalhe.len()));
            let gravador = Gravador {
                prende_o_pendente: Some(motor.caminho_pendente(&config).unwrap()),
                ..Gravador::novo(&[(Status::Erro, 0, detalhe)])
            };
            let e = motor
                .emitir_com(&gravador, &config, &servico())
                .unwrap_err()
                .to_string();
            assert!(!e.contains("apagar"), "{e}");
            assert_eq!(e.contains(AVISO_NADA_SAIU), !detalhe.is_empty(), "{e}");
        }
    }

    /// Sem ler de quem sao as pastas, nada se mostra nem se numera pela pasta da outra empresa.
    #[test]
    fn sem_ler_de_quem_sao_as_notas_e_erro() {
        let (_p, motor) = duas_na_mesma_pasta("empresa-ilegivel");
        trocar_o_cnpj(&motor, "11222333000181");
        trocar_o_cnpj(&motor, "12ABC34501DE35");
        assert!(motor.notas_emitidas().unwrap().is_empty());
        std::fs::remove_file(motor.caminho_do_dono()).unwrap();
        std::fs::create_dir(motor.caminho_do_dono()).unwrap();
        assert!(motor.notas_emitidas().is_err());
        assert!(motor.empresa().is_err());
    }

    /// Sem conseguir ler as notas, a nota mensal nao aparece como devida: a tela diz o erro.
    #[test]
    fn a_mensal_nao_vira_devida_quando_as_notas_nao_se_leem() {
        let (_p, motor, config) = com_empresa("mensal-sem-ler");
        assert!(motor.mensais().unwrap().is_empty());
        let pasta = motor.pasta_notas(&config).unwrap();
        std::fs::create_dir_all(&pasta).unwrap();
        std::fs::write(pasta.join("indice.json"), b"{estragada").unwrap();
        assert!(motor.mensais().is_err());
    }

    /// O salvar recusado pelo numero nao muda pasta nenhuma: a empresa tentada nao vira dona das notas da outra.
    #[test]
    fn a_troca_recusada_pelo_numero_nao_deixa_rastro() {
        let (_p, motor, _) = com_empresa("troca-recusada");
        let a = Empresa {
            proximo_numero: 500,
            ..motor.empresa().unwrap()
        };
        motor.salvar_empresa(a.clone()).unwrap();
        let e = motor
            .salvar_empresa(Empresa {
                cnpj: "11222333000262".into(),
                proximo_numero: 31,
                ..a
            })
            .unwrap_err();
        assert!(e.to_string().contains("nao pode voltar"), "{e}");
        assert!(!motor.caminho_do_dono().exists());
        assert_eq!(motor.empresa().unwrap().proximo_numero, 500);
    }

    /// A copia da numeracao que falhou no meio nao passa por pronta: a nova tentativa leva os dois ambientes.
    #[test]
    fn a_numeracao_copiada_pela_metade_se_refaz() {
        let (_p, motor) = duas_na_mesma_pasta("copia-pela-metade");
        trocar_o_cnpj(&motor, "11222333000181");
        trocar_o_cnpj(&motor, "12ABC34501DE35");
        for (producao, proximo_numero) in [(true, 500), (false, 30)] {
            motor
                .salvar_empresa(Empresa {
                    producao,
                    proximo_numero,
                    ..motor.empresa().unwrap()
                })
                .unwrap();
        }
        // o que sobrou de uma tentativa interrompida
        let resto = motor.pasta.join(PASTA_NOTAS).join("12ABC34502DE06.novo");
        std::fs::create_dir_all(resto.join("producao").join("estado.json")).unwrap();
        trocar_o_cnpj(&motor, "12ABC34502DE06");
        let em = |producao| {
            motor
                .proximo_numero_em(String::new(), producao, "1".into())
                .unwrap()
        };
        assert_eq!((em(true), em(false)), (500, 30));
        assert!(!resto.exists());
    }

    /// A lista de um ambiente que nao se le nao impede a troca, e nada sai da vista.
    #[test]
    fn a_lista_ilegivel_nao_impede_trocar_de_empresa() {
        let (_p, motor, config) = com_empresa_da_nota("lista-ilegivel");
        let gravador = Gravador::novo(&[(Status::Autorizada, 200, "")]);
        motor.emitir_com(&gravador, &config, &servico()).unwrap();
        let producao = motor.pasta.join(PASTA_NOTAS).join("producao");
        std::fs::create_dir_all(&producao).unwrap();
        std::fs::write(producao.join("indice.json"), b"{estragada").unwrap();
        trocar_o_cnpj(&motor, "11222333000262");
        assert_eq!(motor.notas_emitidas().unwrap().len(), 1);
    }

    /// A lista que sumiu com o XML na pasta se refaz sozinha: no aparelho nao ha linha de comando para isso.
    #[test]
    fn a_lista_que_sumiu_se_refaz_no_aparelho() {
        let (_p, motor, config) = com_empresa_da_nota("lista-sumida");
        let gravador = Gravador::novo(&[(Status::Autorizada, 200, "")]);
        let nota = motor.emitir_com(&gravador, &config, &servico()).unwrap();
        std::fs::remove_file(motor.pasta_notas(&config).unwrap().join("indice.json")).unwrap();
        assert_eq!(motor.notas_emitidas().unwrap()[0].chave, nota.chave);
        assert_eq!(motor.empresa().unwrap().proximo_numero, 2);
    }

    /// Sem internet nada sai, e a tela nao assusta com "PODE ter sido emitida".
    #[test]
    fn sem_internet_nada_fica_pendente_mas_a_pendente_de_antes_continua() {
        let (_p, motor, config) = com_empresa("sem-internet");
        let gravador = Gravador::novo(&[
            (Status::Pendente, 0, "rede: sem conexao"),
            (Status::Pendente, 0, "tempo esgotado"),
            (Status::Pendente, 0, "rede: sem conexao"),
        ]);
        let e = motor
            .emitir_com(&gravador, &config, &servico())
            .unwrap_err();
        assert!(e.to_string().contains("nada foi enviado"), "{e}");
        assert!(motor.pendente().unwrap().is_none());
        let sem_resposta = || motor.notas(&config).unwrap().sem_resposta().unwrap().len();
        assert_eq!(sem_resposta(), 0, "o pacote do mes avisaria de uma nota");
        // a que esgotou o tempo pode ter saido, e continua pendente mesmo que o reenvio nem conecte
        assert!(motor.emitir_com(&gravador, &config, &servico()).is_err());
        assert!(motor.reenviar_com(&gravador, &config).is_err());
        assert!(motor.pendente().unwrap().is_some());
        assert_eq!(sem_resposta(), 1);
    }

    /// Desistiu da que PODE ter saido, e a nota seguinte, com o mesmo numero, nem conectou: a de antes continua a conferir.
    #[test]
    fn sem_internet_nao_esquece_a_que_pode_ter_saido_antes() {
        let (_p, motor, config) = com_empresa("sem-internet-antes");
        let gravador = Gravador::novo(&[
            (Status::Pendente, 0, "tempo esgotado"),
            (Status::Pendente, 0, CONEXAO_NAO_ABRIU),
        ]);
        assert!(motor.emitir_com(&gravador, &config, &servico()).is_err());
        motor.desistir_pendente().unwrap();
        let antes = motor.notas(&config).unwrap().sem_resposta().unwrap();
        assert_eq!(antes.len(), 1);
        // a anotacao ilegivel de outra nota nao impede de devolver a desta
        let pasta = motor.pasta_notas(&config).unwrap().join("sem_resposta");
        let ilegivel = pasta.join("1-999-teste.json");
        std::fs::write(&ilegivel, "{").unwrap();
        let mut outra = servico();
        outra.valor = "200,00".into();
        assert!(motor.emitir_com(&gravador, &config, &outra).is_err());
        std::fs::remove_file(&ilegivel).unwrap();
        // com o valor dela, e nao o da que nem conectou
        assert_eq!(motor.notas(&config).unwrap().sem_resposta().unwrap(), antes);
    }

    /// O mesmo numero em outra serie e' outra nota: a falha de uma nao tira da conferencia a que pode ter saido.
    #[test]
    fn sem_internet_nao_esquece_a_de_outra_serie() {
        let (_p, motor, mut config) = com_empresa("sem-internet-serie");
        let gravador = Gravador::novo(&[
            (Status::Pendente, 0, "tempo esgotado"),
            (Status::Pendente, 0, CONEXAO_NAO_ABRIU),
        ]);
        assert!(motor.emitir_com(&gravador, &config, &servico()).is_err());
        motor.desistir_pendente().unwrap();
        let antes = motor.notas(&config).unwrap().sem_resposta().unwrap();
        assert_eq!(antes.len(), 1);
        config.emitente.serie = "2".into();
        assert!(motor.emitir_com(&gravador, &config, &servico()).is_err());
        assert_eq!(motor.notas(&config).unwrap().sem_resposta().unwrap(), antes);
    }

    /// A lista da empresa de antes que nao se le so' agora: a troca nao acontece, em vez de juntar as duas para sempre.
    #[test]
    fn a_leitura_que_falha_na_troca_nao_junta_as_empresas() {
        let (_p, motor, config) = com_empresa_da_nota("troca-sem-ler");
        let gravador = Gravador::novo(&[(Status::Autorizada, 200, "")]);
        motor.emitir_com(&gravador, &config, &servico()).unwrap();
        let da_a = motor.empresa().unwrap();
        let lista = motor.pasta_notas(&config).unwrap().join("indice.json");
        let guardada = lista.with_extension("guardada");
        std::fs::rename(&lista, &guardada).unwrap();
        std::fs::create_dir(&lista).unwrap();
        let b = Empresa {
            cnpj: "11222333000262".into(),
            proximo_numero: 1,
            ..da_a
        };
        assert!(motor.salvar_empresa(b.clone()).is_err());
        std::fs::remove_dir(&lista).unwrap();
        std::fs::rename(&guardada, &lista).unwrap();
        assert_eq!(motor.empresa().unwrap().cnpj, config.emitente.cnpj);
        motor.salvar_empresa(b).unwrap();
        assert!(motor.notas_emitidas().unwrap().is_empty());
    }

    #[test]
    fn recusa_antes_de_enviar_nao_congela() {
        let (_p, motor, config) = com_empresa("recusa");
        let gravador = Gravador::novo(&[(Status::Erro, 0, "")]);
        let erro = motor
            .emitir_com(&gravador, &config, &servico())
            .unwrap_err();
        assert!(!erro.to_string().contains("Tentar de novo"), "{erro}");
        assert!(motor.pendente().unwrap().is_none());
        // erro com rede (HTTP ou detalhe) congela
        let gravador = Gravador::novo(&[(Status::Erro, 500, "")]);
        assert!(motor.emitir_com(&gravador, &config, &servico()).is_err());
        assert!(motor.pendente().unwrap().is_some());
    }

    #[test]
    fn desistir_libera_e_pendente_ilegivel_nao_trava() {
        let (_p, motor, config) = com_empresa("desistir");
        let gravador = Gravador::novo(&[(Status::Pendente, 0, "x")]);
        assert!(motor.emitir_com(&gravador, &config, &servico()).is_err());
        motor.desistir_pendente().unwrap();
        assert!(motor.pendente().unwrap().is_none());
        // sem pendente, a emissao segue ate o certificado (que este teste nao tem)
        let erro = motor.emitir("x".into(), servico()).unwrap_err();
        assert!(!erro.to_string().contains("sem confirmacao"), "{erro}");
        assert!(motor.reenviar_com(&gravador, &config).is_err());

        std::fs::write(motor.caminho_pendente(&config).unwrap(), "{nao e json").unwrap();
        assert!(motor
            .pendente()
            .unwrap_err()
            .to_string()
            .contains("ilegivel"));
        assert!(motor.emitir("x".into(), servico()).is_err());
        motor.desistir_pendente().unwrap();
        assert!(motor.pendente().unwrap().is_none());
        motor.desistir_pendente().unwrap();
    }

    #[test]
    fn municipio_pelo_nome_ou_pelo_codigo() {
        let r = procurar_municipios("uberaba".into());
        assert_eq!(
            r,
            [MunicipioAchado {
                codigo: "3170107".into(),
                nome: "Uberaba".into(),
                uf: "MG".into()
            }]
        );
        assert_eq!(
            procurar_municipios("sao jose rio preto".into())[0].nome,
            "São José do Rio Preto"
        );
        assert_eq!(procurar_municipios("a".into()).len(), 30);
        assert!(procurar_municipios(" ".into()).is_empty());
        assert_eq!(municipio("3170107".into()).unwrap().nome, "Uberaba");
        assert_eq!(municipio(" 3550308 ".into()).unwrap().uf, "SP");
        assert!(municipio("317010".into()).is_none());
        assert!(municipio("0000000".into()).is_none());
    }

    #[test]
    fn codigo_de_servico_por_palavra_ou_pelo_codigo() {
        let r = procurar_codigos_servico("cabeleireiro".into());
        assert!(!r.is_empty());
        assert!(r.iter().all(|c| c.codigo.len() == 6));
        assert!(r
            .iter()
            .all(|c| rustnf::texto::sem_acento(&c.descricao).contains("cabeleireiro")));
        assert!(procurar_codigos_servico("  ".into()).is_empty());
        assert!(procurar_codigos_servico("1401".into())
            .iter()
            .all(|c| c.codigo.contains("1401")));
        assert_eq!(codigo_servico("140101".into()).unwrap().codigo, "140101");
        assert!(codigo_servico("140100".into()).is_none());
    }

    #[test]
    fn valor_com_milhar_e_centavos() {
        assert_eq!(valor_para_tela("10"), "10,00");
        assert_eq!(valor_para_tela("10.5"), "10,50");
        assert_eq!(valor_para_tela("1234.56"), "1.234,56");
        assert_eq!(valor_para_tela("1234567"), "1.234.567,00");
        assert_eq!(valor_para_tela("0.99"), "0,99");
        assert_eq!(valor_para_tela("abc"), "abc");
    }

    #[test]
    fn chave_do_cadastro_sem_barra_curta_e_sem_repetir() {
        assert_eq!(apelido_livre("Servico a/b\nc", "1", &[]), "Servico a b c");
        let longo = "x".repeat(80);
        assert_eq!(apelido_livre(&longo, "1", &[]).chars().count(), TETO_CHAVE);
        let existentes = vec!["Ana".to_string(), "ana (9999)".to_string()];
        assert_eq!(
            apelido_livre("ANA", "123459999", &existentes),
            "ANA (9999-2)"
        );
        let cheio = vec!["x".repeat(TETO_CHAVE)];
        let c = apelido_livre(&longo, "1234", &cheio);
        assert!(c.ends_with(" (1234)") && c.chars().count() == TETO_CHAVE);
    }

    /// Um pedido a Receita por vez: com outro em andamento, emitir, substituir, reenviar e cancelar recusam na hora,
    /// sem tocar na pasta nem na rede; terminado o primeiro, a vez volta.
    #[test]
    fn um_pedido_a_receita_por_vez() {
        let p = Pasta::nova("vez");
        let m = Motor::novo(p.texto());
        let vez = m.vez().unwrap();
        let ocupado = |e: ErroMotor| assert!(e.to_string().contains("espere o resultado"), "{e}");
        ocupado(m.emitir("x".into(), servico()).unwrap_err());
        ocupado(m.reenviar_pendente("x".into()).unwrap_err());
        ocupado(
            m.cancelar("x".into(), "c".into(), "1".into(), "j".into())
                .unwrap_err(),
        );
        ocupado(
            m.substituir("x".into(), "c".into(), "1".into(), "t".into(), servico())
                .unwrap_err(),
        );
        // P2 1.3/1.4 (varredura de 15/12): desistir, conferir o cancelamento e salvar a empresa tambem esperam a vez
        ocupado(m.desistir_pendente().unwrap_err());
        ocupado(m.conferir_cancelamento("x".into(), "c".into()).unwrap_err());
        ocupado(m.salvar_empresa(m.empresa().unwrap()).unwrap_err());
        drop(vez);
        assert!(m.vez().is_ok());
    }

    /// A2 (erros-basicos 15/12): a Activity recriada (girar a tela) cria OUTRO `Motor` sobre a mesma pasta enquanto o
    /// pedido do primeiro segue no ar. A vez e' da pasta, nao do `Motor`: o segundo recusa; outra pasta nao esbarra.
    #[test]
    fn a_vez_e_da_pasta_e_vale_para_outro_motor() {
        let p = Pasta::nova("vez-recriada");
        let primeiro = Motor::novo(p.texto());
        let vez = primeiro.vez().unwrap();
        let recriado = Motor::novo(p.texto());
        let e = recriado.emitir("x".into(), servico()).unwrap_err();
        assert!(e.to_string().contains("espere o resultado"), "{e}");
        let outra = Pasta::nova("vez-outra");
        assert!(Motor::novo(outra.texto()).vez().is_ok());
        drop(vez);
        assert!(recriado.vez().is_ok());
    }
}
