// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A forma do arquivo de configuracao. Nao ha campo de senha nem de token: segredo nunca fica no arquivo.

use std::collections::BTreeMap;

use rustnf::assinatura::xmldsig::Algoritmo;
use serde::{Deserialize, Serialize};

/// O arquivo inteiro. Toda secao e todo campo tem padrao; campo desconhecido e' recusado.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    /// Dados do prestador que completam o pedido da DPS.
    pub emitente: Emitente,
    /// Certificado e ambiente da Sefin Nacional.
    pub sefin: Sefin,
    /// Pasta das notas autorizadas.
    pub notas: Notas,
    /// NF-e (modelo 55): o que ela precisa alem do `[emitente]` e do `[sefin]`.
    pub nfe: super::Nfe,
    /// NFC-e (modelo 65): serie, ambiente, QR Code e cupom proprios; o resto vem de `[nfe]` e `[emitente]`.
    #[serde(skip_serializing_if = "super::Nfce::e_padrao")]
    pub nfce: super::Nfce,
    /// Opcoes do DANFSe.
    pub danfse: Danfse,
    /// API HTTP e MCP.
    pub servidor: Servidor,
    /// Preferencias da interface de desktop (a linha de comando nao as usa).
    pub interface: Interface,
    /// `[reforma]`: o inicio da cobranca do IBS/CBS, quando nao for o da biblioteca.
    #[serde(skip_serializing_if = "Reforma::e_padrao")]
    pub reforma: Reforma,
    /// Aliquotas publicadas por ano, para a previa do IBS/CBS.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub aliquotas: Vec<Aliquota>,
    /// `[agente]`: o pedido de uma IA que espera a confirmacao de uma pessoa.
    #[serde(skip_serializing_if = "Agente::e_padrao")]
    pub agente: Agente,
    /// `[limites]`: tetos de valor e de quantidade para o que sai por HTTP, MCP e confirmacao. Ausente = sem limite.
    #[serde(skip_serializing_if = "Limites::e_padrao")]
    pub limites: Limites,
    /// `[stripe]`: a venda paga no Stripe que vira NFS-e (o webhook do servidor). Ausente = desligada.
    #[serde(skip_serializing_if = "super::Stripe::e_padrao")]
    pub stripe: super::Stripe,
}

/// `[emitente]`: so' completa o que o pedido nao traz (nunca sobrescreve).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Emitente {
    /// CNPJ do prestador (`prestador.documento`). Use este OU `cpf`.
    pub cnpj: String,
    /// CPF do prestador (`prestador.documento`).
    pub cpf: String,
    /// Razao social ou nome (`prestador.nome`).
    pub nome: String,
    /// Inscricao municipal (`prestador.im`).
    pub inscricao_municipal: String,
    /// Codigo IBGE do municipio emissor, 7 digitos (`cmun_emissor`).
    pub municipio: String,
    /// 1 nao optante, 2 MEI, 3 ME/EPP (`prestador.op_simples`).
    pub op_simples: u8,
    /// Regime de apuracao do Simples Nacional (`prestador.apuracao_sn`); 0 = nao informar.
    pub regime_apuracao: u8,
    /// Regime especial de tributacao (`prestador.regime_especial`); 0 = nenhum.
    pub regime_especial: u8,
    /// Serie da DPS (`serie`), ate 5 digitos; vazio = a do pedido ou 1.
    pub serie: String,
    /// Aliquota padrao do ISS, em percentual (`valores.municipal.aliquota`, ex. `2.00`); vazio = nao informar. So'
    /// completa a DPS em que a aliquota precisa ir ([`aliquota_iss_vai_na_dps`]): em municipio conveniado ao sistema
    /// nacional, a Sefin usa a aliquota do municipio e recusa a informada (Anexo I, E0617 e E0625).
    pub aliquota_iss: String,
}

/// A aliquota do ISS vai na DPS? So' com ISS tributavel (`tributacao` 1), sem regime especial, fora do MEI, e, para
/// ME/EPP, so' com o ISS retido (Anexo I v1.01: E0600 MEI, E0602 tributacao, E0604 regime especial, E0621/E0628
/// ME/EPP com retencao, E0625 ME/EPP sem retencao com convenio ativo). Para nao optante depende do convenio do
/// municipio (E0617/E0619), que so' quem configura sabe: vale.
#[must_use]
pub fn aliquota_iss_vai_na_dps(
    op_simples: u8,
    regime_especial: u8,
    tributacao: u8,
    retencao: u8,
) -> bool {
    tributacao == 1
        && regime_especial == 0
        && match op_simples {
            2 => false,
            3 => matches!(retencao, 2 | 3),
            _ => true,
        }
}

impl Default for Emitente {
    fn default() -> Self {
        Self {
            cnpj: String::new(),
            cpf: String::new(),
            nome: String::new(),
            inscricao_municipal: String::new(),
            municipio: String::new(),
            op_simples: 1,
            regime_apuracao: 0,
            regime_especial: 0,
            serie: String::new(),
            aliquota_iss: String::new(),
        }
    }
}

/// `[sefin]`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Sefin {
    /// `producao` ou `restrita`.
    pub ambiente: String,
    /// Caminho do certificado A1 (`.pfx` ou `.p12`). A senha nao vem para ca: fica no cofre do sistema ou no
    /// ambiente.
    pub pfx: String,
    /// Tempo limite de cada chamada a Sefin, em segundos.
    pub tempo_limite_s: u64,
    /// Segundos subtraidos do relogio ao preencher o `dhEmi` que o pedido nao traz.
    pub folga_relogio_s: u32,
    /// Algoritmo da assinatura da DPS e dos eventos: `sha256` (padrao) ou `sha1`.
    pub assinatura: String,
    /// Leiaute da NFS-e em producao: `auto` (padrao: 1.01, NT 004, nos endpoints em uso) ou `nt009` (1.02, NT 009, nos
    /// endpoints novos da Sefin Nacional). Na producao restrita nao muda nada: ela recebe so' o 1.02.
    pub leiaute: String,
    /// Arquivo PEM com uma raiz de confianca a mais para o TLS (servidor de teste). Vazio = so' as raizes que a biblioteca ja traz.
    /// Vazio, nao vai para o arquivo gravado: a versao anterior do programa recusa campo que nao conhece.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub ca_pem: String,
    /// Enderecos que trocam os oficiais, por servico (`sefin` = a base da Sefin Nacional; `adn` = a do Ambiente de Dados
    /// Nacional, das notas recebidas): para um servidor de teste. `https`, ou `http` so' no proprio computador; em
    /// producao, so' endereco `.gov.br`.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub urls: BTreeMap<String, String>,
}

impl Sefin {
    /// O host (`host:porta`) de `[sefin.urls]` que nao e' do governo, se houver. A nota que vai la nao vale.
    #[must_use]
    pub fn endereco_nao_oficial(&self) -> Option<String> {
        super::nfe::endereco_de_fora(&self.urls)
    }

    /// O algoritmo de assinatura configurado. Texto fora de `sha1` e `sha256`, que [`Config::validar`] recusa, cai no
    /// padrao.
    #[must_use]
    pub fn algoritmo(&self) -> Algoritmo {
        Algoritmo::de_nome(&self.assinatura).unwrap_or_default()
    }
}

impl Default for Sefin {
    fn default() -> Self {
        Self {
            ambiente: "restrita".into(),
            pfx: String::new(),
            tempo_limite_s: 60,
            folga_relogio_s: 60,
            assinatura: Algoritmo::default().nome().into(),
            leiaute: rustnf::nfse::dps::LEIAUTE_AUTO.into(),
            ca_pem: String::new(),
            urls: BTreeMap::new(),
        }
    }
}

/// `[notas]`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Notas {
    /// Pasta onde guardar as notas autorizadas e a numeracao; vazio = nao guardar.
    pub pasta: String,
}

/// `[danfse]`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Danfse {
    /// Canhoto de cientificacao no rodape.
    pub canhoto: bool,
}

impl Default for Danfse {
    fn default() -> Self {
        Self { canhoto: true }
    }
}

/// Os temas aceitos em `[interface].tema`.
pub const TEMAS: [&str; 3] = ["sistema", "claro", "escuro"];

/// `[interface]`: preferencias da interface de desktop.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Interface {
    /// Tema da interface: `sistema` (segue o do Windows, padrao), `claro` ou `escuro`.
    pub tema: String,
}

impl Default for Interface {
    fn default() -> Self {
        Self {
            tema: TEMAS[0].into(),
        }
    }
}

/// `[servidor]`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Servidor {
    /// Endereco IP de escuta.
    pub endereco: String,
    /// Porta de escuta (0 = qualquer porta livre).
    pub porta: u16,
    /// Teto do corpo da requisicao, em bytes.
    pub limite_corpo: usize,
    /// Tempo limite de cada requisicao, em segundos.
    pub tempo_limite_s: u64,
    /// Origens extras aceitas no cabecalho `Origin`, alem do proprio computador.
    pub origens_permitidas: Vec<String>,
}

impl Default for Servidor {
    fn default() -> Self {
        Self {
            endereco: "127.0.0.1".into(),
            porta: 8080,
            limite_corpo: 1024 * 1024,
            tempo_limite_s: 60,
            origens_permitidas: Vec::new(),
        }
    }
}

/// `[[aliquotas]]`: o que o Senado ou o ente publicou para um ano (texto decimal, percentual).
/// 2027-2028: `cbs_referencia` (a biblioteca tira 0,1 ponto percentual) ou `cbs`; 2029 em diante: `cbs`, `ibs_uf`
/// e `ibs_mun`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Aliquota {
    /// Ano do fato gerador.
    pub ano: i32,
    /// CBS de referencia (2027-2028).
    pub cbs_referencia: String,
    /// CBS.
    pub cbs: String,
    /// IBS estadual.
    pub ibs_uf: String,
    /// IBS municipal.
    pub ibs_mun: String,
    /// Norma que publicou as aliquotas.
    pub fonte: String,
}

impl Default for Aliquota {
    fn default() -> Self {
        Self {
            ano: 2027,
            cbs_referencia: String::new(),
            cbs: String::new(),
            ibs_uf: String::new(),
            ibs_mun: String::new(),
            fonte: String::new(),
        }
    }
}

/// `[reforma]`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Reforma {
    /// Inicio da cobranca do IBS/CBS (`AAAA-MM-DD`, dia 1o de um mes de 2027): os meses de 2027 antes dele seguem as
    /// regras do periodo de testes de 2026. Vazio = o da biblioteca
    /// ([`rustnf::reforma::calendario::INICIO_COBRANCA_PADRAO`], hoje o do acordo nas ADIs 8.053 e 8.071, 1o/3/2027).
    pub inicio_cobranca: String,
}

impl Reforma {
    pub(super) fn e_padrao(&self) -> bool {
        self.inicio_cobranca.trim().is_empty()
    }
}

/// Validade padrao do pedido aguardando confirmacao, em horas.
pub const VALIDADE_PADRAO_HORAS: u32 = 24;
/// Menor validade aceita, em horas.
pub const VALIDADE_MINIMA_HORAS: u32 = 1;
/// Maior validade aceita, em horas (7 dias).
pub const VALIDADE_MAXIMA_HORAS: u32 = 168;

/// `[agente]`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Agente {
    /// Por quantas horas um pedido aguardando confirmacao vale (1 a 168; padrao 24).
    pub validade_horas: u32,
}

impl Default for Agente {
    fn default() -> Self {
        Self {
            validade_horas: VALIDADE_PADRAO_HORAS,
        }
    }
}

impl Agente {
    pub(super) fn e_padrao(&self) -> bool {
        *self == Self::default()
    }
}

/// `[limites]`: todos opcionais. Valores em reais, texto decimal (`1500`, `1500.50` ou `1500,50`).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Limites {
    /// Valor maximo de uma nota. Vazio = sem limite.
    pub valor_maximo_nota: String,
    /// Soma maxima, em reais, das notas do dia (NFS-e, NF-e e NFC-e autorizadas; as canceladas contam). Vazio =
    /// sem limite.
    pub valor_maximo_dia: String,
    /// Quantidade maxima de notas no dia. Ausente = sem limite.
    pub notas_maximo_dia: Option<u32>,
}

impl Limites {
    pub(super) fn e_padrao(&self) -> bool {
        *self == Self::default()
    }

    /// Algum limite esta configurado?
    #[must_use]
    pub fn ativo(&self) -> bool {
        !self.e_padrao()
    }
}
