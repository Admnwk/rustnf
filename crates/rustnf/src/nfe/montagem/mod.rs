// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Montagem e assinatura da NF-e (modelo 55) e da NFC-e (modelo 65), leiaute 4.00 com o IBS/CBS: do pedido em JSON ate o XML assinado,
//! sem rede. **Nao envia** a nota: o envio e' do `nfe::sefaz` (feature `nfe_sefaz`).
//!
//! * [`nota_de_json`] le o pedido ([`Nota`]); [`campos_desconhecidos`] e [`nota_de_json_estrito`] tratam o campo
//!   que o pedido traz e o leiaute nao conhece;
//! * [`conferir`] devolve as rejeicoes do MOC e das Notas Tecnicas que a nota levaria, para corrigir ANTES de gastar
//!   o numero; [`montar`] ja' recusa, com o campo e o codigo da rejeicao, o que o leiaute nao aceita;
//! * [`montar`] escreve o `infNFe` na ordem do XSD (pacote PL_010h) e calcula os totais; a mesma entrada da o mesmo
//!   XML (a data de emissao e o `cNF` vem do pedido);
//! * [`assinar`] assina o `infNFe` com o certificado A1 (RSA-SHA1 e digest SHA-1, os unicos que o XSD da NF-e
//!   aceita);
//! * [`avisos`] (e `Montada::avisos`) lista o que a nota tem de estranho sem ser recusado: PIS/COFINS que nao combinam com
//!   o regime informado, o Simples sem regime regular com CST que exige o `gIBSCBS` e o CFOP que a Tabela de CFOP nao
//!   admite ou de combustivel sem o grupo `comb`. Aviso nunca impede a montagem;
//! * o CFOP x finalidade da NF-e 55 (rejeicoes 327, 1179 e 328) e o CFOP da retencao do transporte (722) saem da Tabela
//!   de CFOP do Portal ([`crate::cfop`]).
//!
//! * a NFC-e (modelo 65) e a NF-e com `tpImp` 6 (DANFE Simplificado Tipo 2) seguem as regras da NT 2026.002 (modulo
//!   `nfce`, cada uma com o codigo da rejeicao), saem de [`assinar`] com o QR Code (`infNFeSupl`, versao 3 sem CSC) e
//!   de [`assinar_com`] com a versao 2 e o [`Csc`]; [`prazo_de_transmissao`] da o fim do prazo da contingencia off-line
//!   (`tpEmis` 9).
//!
//! * o Imposto Seletivo do item (`seletivo` do pedido, NT 2026.013) sai no grupo `IS` do leiaute novo, com o `ISTot`; o
//!   esquema XSD dele ainda nao foi publicado (modulo `seletivo`).
//!
//! Fora desta entrega: imposto de importacao, `detExport`, armamento, `NVE`, `ISSQN`, `retTrib`,
//! `obsCont`, `obsFisco`, `procRef`, `cana`, `agropecuario` e `impostoDevol`, e o envio. O que o pedido pede e a
//! montagem ainda nao faz e' recusado com erro claro; nada sai pela metade.
//!
//! Fontes: MOC 7.00 (Anexo I), NT 2025.002 (IBS/CBS/IS), NT 2026.005 (Simples Nacional), NT 2026.008 (valor liquido do
//! produto) e o pacote de esquemas PL_010h v1.03; a lista esta em `docs/FONTES.md`. O formato do pedido esta em
//! `docs/NFE_PEDIDO.md`.

use std::collections::BTreeMap;

use chrono::{Datelike, NaiveDate};

use super::vigencias::{self, Ambiente};
use crate::chave_dfe;
use crate::reforma::aliquotas::tributos_somam_no_total;
use crate::reforma::calculo::{totalizar, vnftot, ItemIbsCbs};

mod assinar;
mod avisos;
mod cfop_devolucao;
mod cobr;
mod comb;
mod contingencia;
pub mod difal;
mod esquema;
mod esquema_grupos;
mod etiqueta;
mod exporta;
mod formato;
mod gtin;
mod icms;
mod icms_mono;
mod icms_regras;
mod ide;
mod item;
mod json;
mod json_grupos;
mod modelo;
mod nfce;
mod partes;
mod previsao;
mod produto;
mod qrcode;
mod regras;
mod seletivo;
mod total;
mod transp;
mod uf_dest;

pub use assinar::{assinar, assinar_com};
pub use avisos::{avisos, Aviso, RegimePisCofins, TipoAviso};
pub use cobr::{Cobranca, Duplicata, Fatura};
pub use comb::{Cide, Combustivel, Encerrante, OrigemComb};
pub use contingencia::prazo_de_transmissao;
pub use esquema::{campos_conhecidos, campos_desconhecidos, nota_de_json_estrito};
pub use exporta::{Compra, Exportacao, Intermediador};
pub use formato::{ErroMontagem, Res};
pub use gtin::conferir_gtin;
pub use json::nota_de_json;
pub use modelo::{
    Cartao, CompraGov, Destinatario, DfeRef, Emitente, Endereco, Fornecimento, Icms, Ipi, Item,
    Local, Montada, Nota, Pagamento, PisCofins, RespTec, Veiculo,
};
pub use previsao::{previsao, previsao_do_pedido, Mudanca, Recusa};
pub use produto::{Medicamento, Rastro};
pub use qrcode::{hash_v2, ufs_com_qrcode, url_chave, url_qrcode, Csc, OpcoesQr};
pub use regras::conferir;
pub use total::AVISO_VALOR_COMERCIAL;
pub use transp::{RetencaoIcms, Transportadora, Transporte, VeiculoTransp, VolumeTransp};

use cobr::cobr;
use exporta::{compra, exporta, inf_intermed};
#[cfg(feature = "nfe_sefaz")]
pub(crate) use formato::documento as documento_cnpj_cpf;
pub(crate) use formato::na_uf;
pub(crate) use formato::uf_codigo;
#[cfg(feature = "nfe_sefaz")]
pub(crate) use formato::{dh, esc, filtrar, uf_sigla, Dec};
use formato::{erro, erro_r};
use ide::{finalidade, ide};
use item::det;
use partes::{
    cred_pres_esquema, d_perda_pl010i, dest, dfe_ref_pl010i, emit, local, pag_antecipado,
    red_bc_pl010i, refs_do_item, regime_sn, vigencia_pl010h, vigencia_pl010i,
};
use total::{inf_adic, pag, resp_tec, total, Ac};
use transp::transp;

/// Espaco de nomes do XML da NF-e.
pub const NS: &str = "http://www.portalfiscal.inf.br/nfe";
/// Versao do leiaute.
pub const VERSAO: &str = "4.00";
/// `xProd` do primeiro item em homologacao com DANFE simplificado (`tpImp` 6).
pub(crate) const HOM_XPROD: &str =
    "NOTA FISCAL EMITIDA EM AMBIENTE DE HOMOLOGACAO - SEM VALOR FISCAL";
/// `xNome` do destinatario em homologacao (regra do MOC: a nota de teste leva este texto).
pub(crate) const HOM_NOME_DEST: &str = "NF-E EMITIDA EM AMBIENTE DE HOMOLOGACAO - SEM VALOR FISCAL";
/// `cEAN` e `cEANTrib` do produto sem GTIN.
pub(crate) const SEM_GTIN: &str = "SEM GTIN";
/// `verProc` quando o pedido nao traz.
pub(crate) const VER_PROC: &str = concat!("rustnf ", env!("CARGO_PKG_VERSION"));

/// Escritor do XML: texto escapado nas folhas, tags abertas e fechadas na mao (a ordem e' a do XSD).
pub(crate) struct X(String);

impl X {
    fn t(&mut self, tag: &str, v: &str) {
        self.0
            .push_str(&format!("<{tag}>{}</{tag}>", formato::esc(v)));
    }
    fn o(&mut self, tag: &str, v: &Option<String>) {
        if let Some(v) = v {
            self.t(tag, v);
        }
    }
    fn abre(&mut self, tag: &str) {
        self.0.push_str(&format!("<{tag}>"));
    }
    fn fecha(&mut self, tag: &str) {
        self.0.push_str(&format!("</{tag}>"));
    }
}

/// `tpImp` da nota: o do pedido ou o padrao do modelo (1, DANFE retrato, na NF-e; 4, DANFE NFC-e, na NFC-e).
pub(crate) fn tp_imp(n: &Nota) -> i64 {
    n.tp_imp.unwrap_or(if n.modelo == 65 { 4 } else { 1 })
}

/// `indFinal` da nota: o do pedido ou o padrao do modelo (0, normal, na NF-e; 1, consumidor final, na NFC-e).
pub(crate) fn ind_final(n: &Nota) -> i64 {
    n.ind_final.unwrap_or(i64::from(n.modelo == 65))
}

/// `indPres` da nota: o do pedido ou o padrao do modelo (9, outros, na NF-e; 1, presencial, na NFC-e).
pub(crate) fn ind_pres(n: &Nota) -> i64 {
    n.ind_pres.unwrap_or(if n.modelo == 65 { 1 } else { 9 })
}

/// `indIntermed` da nota (B25c): o do pedido; sem ele, 0 (sem intermediador ou site proprio) quando o `indPres` e' 2, 3,
/// 4 ou 9, os que o pedem (regra 434 do MOC 7.00, Anexo I, NT 2020.006). Nos outros `indPres` fica de fora (435).
pub(crate) fn ind_intermed(n: &Nota) -> Option<i64> {
    n.ind_intermed
        .or_else(|| matches!(ind_pres(n), 2 | 3 | 4 | 9).then_some(0))
}

/// Sigla da UF do emitente, conferida.
pub(crate) fn uf_nota(n: &Nota) -> Res<String> {
    let uf = n.emit.endereco.uf.trim().to_uppercase();
    if uf_codigo(&uf).is_none() {
        return Err(erro(
            format!("UF do emitente invalida: {:?}", n.emit.endereco.uf),
            "enderEmit/UF",
        ));
    }
    Ok(uf)
}

/// Inicio da vigencia de uma regra no ambiente da nota (`tpAmb` 1 = producao; o resto, homologacao). A chave tem de
/// existir em [`vigencias`]; um teste confere todas as que a montagem usa.
pub(crate) fn vigencia(chave: &str, tp_amb: i64) -> NaiveDate {
    let amb = if tp_amb == 1 {
        Ambiente::Producao
    } else {
        Ambiente::Homologacao
    };
    vigencias::inicio(chave, amb).unwrap_or(NaiveDate::MIN)
}

/// O defeito da chave de 44 posicoes em texto, ou `None` se ela e' valida (inclusive o CPF ou CNPJ do emitente). Alem do
/// 55 e do 65, aceita o modelo 59 (CF-e SAT): a nota pode referenciar cupom fiscal, e as NT tratam esse caso
/// (rejeicoes 375 e 679).
pub(crate) fn erro_chave(c: &str) -> Option<String> {
    let k = match chave_dfe::decompor(c, true) {
        Ok(k) => k,
        Err(e) => return Some(e.to_string()),
    };
    match k.erro {
        None => None,
        Some(chave_dfe::ErroChave::Modelo) if k.modelo == "59" => {
            // so' o modelo falhou na ordem da conferencia; falta conferir o emitente
            let valido = if k.emitente_cpf {
                chave_dfe::cpf_valido(&k.emitente)
            } else {
                chave_dfe::cnpj_valido(&k.emitente)
            };
            let e = if k.emitente_cpf {
                chave_dfe::ErroChave::CpfEmitente
            } else {
                chave_dfe::ErroChave::CnpjEmitente
            };
            (!valido).then(|| e.to_string())
        }
        Some(e) => Some(e.to_string()),
    }
}

/// Monta o `infNFe` completo (sem `Signature`) e a chave de acesso. A entrada que o leiaute nao aceita volta como
/// [`ErroMontagem`], com o campo e, quando ha, o codigo da rejeicao.
///
/// # Errors
///
/// [`ErroMontagem`] com o campo do defeito: modelo diferente de 55, `cNF` ausente, campo fora do leiaute,
/// regra do MOC ou da NT conferida antes do envio.
pub fn montar(n: &Nota) -> Res<Montada> {
    montar_interno(n, true)
}

/// A montagem; `com_total` liga as rejeicoes do valor total da NFC-e e as do CFOP x finalidade (o `conferir` as lista a
/// parte).
pub(crate) fn montar_interno(n: &Nota, com_total: bool) -> Res<Montada> {
    // a nota inteira sai pelo inicio da cobranca de quando o pedido foi lido, mesmo que o do processo tenha mudado
    // depois (ou mude agora, em outra thread)
    crate::reforma::calendario::com_inicio_fixo_em(n.inicio_cobranca, || montar_fixo(n, com_total))
}

fn montar_fixo(n: &Nota, com_total: bool) -> Res<Montada> {
    if n.modelo != 55 && n.modelo != 65 {
        return Err(erro(
            format!("modelo {}: use 55 (NF-e) ou 65 (NFC-e)", n.modelo),
            "mod",
        ));
    }
    nfce::primeira(nfce::regras(n))?;
    if n.itens.is_empty() {
        return Err(erro("nota sem itens", "det"));
    }
    if n.itens.len() > 990 {
        return Err(erro("maximo 990 itens", "det"));
    }
    let uf = uf_nota(n)?;
    let emissao_uf = na_uf(&n.emissao, &uf);
    let Some(codigo) = n.codigo else {
        return Err(erro(
            "cNF ausente: informe o codigo numerico (8 digitos); a mesma entrada tem de dar o mesmo XML (veja \
             chave_dfe::gerar_codigo)",
            "cNF",
        ));
    };
    if codigo < 0 || !chave_dfe::codigo_valido(codigo as u64, n.numero.max(0) as u64) {
        return Err(erro_r(
            format!("cNF {codigo} invalido (igual ao nNF ou sequencia proibida)"),
            "cNF",
            "897",
        ));
    }
    let aamm = format!("{:02}{:02}", emissao_uf.year() % 100, emissao_uf.month());
    let (_, doc) = partes::documento_valido(
        &n.emit.documento,
        "emit/CNPJ",
        "do emitente",
        ("401", "207"),
    )?;
    // a chave e a tag saem do mesmo numero: fora do leiaute e' recusado aqui (antes a chave levava 0 e a tag o negativo)
    if !(0..=999).contains(&n.serie) {
        return Err(erro("serie: de 0 a 999 (TSerie)", "serie"));
    }
    if ![1, 2, 3, 4, 5, 6, 7, 9].contains(&n.tp_emis) {
        return Err(erro("tp_emis: 1 a 7 ou 9 (tpEmis do leiaute)", "tpEmis"));
    }
    let chave = chave_dfe::montar(&chave_dfe::Montar {
        cuf: uf_codigo(&uf).unwrap_or(0),
        aamm: &aamm,
        emitente: &doc,
        modelo: n.modelo as u32,
        serie: n.serie.max(0) as u64,
        numero: n.numero.max(0) as u64,
        tp_emis: n.tp_emis.max(0) as u32,
        codigo: Some(codigo as u64),
    })
    .map_err(|e| erro(e.to_string(), "chave"))?;
    let mut x = X(format!(
        "<NFe xmlns=\"{NS}\"><infNFe Id=\"NFe{chave}\" versao=\"{VERSAO}\">"
    ));
    let regime = regime_sn(n)?;
    vigencia_pl010h(n, emissao_uf.date_naive())?;
    vigencia_pl010i(n, emissao_uf.date_naive())?;
    red_bc_pl010i(n, emissao_uf.date_naive())?;
    dfe_ref_pl010i(n, emissao_uf.date_naive())?;
    d_perda_pl010i(n, emissao_uf.date_naive())?;
    cred_pres_esquema(n, emissao_uf.date_naive())?;
    pag_antecipado(n, &chave, emissao_uf.date_naive())?;
    ide::debito_v160(n, emissao_uf.date_naive())?;
    finalidade(n, emissao_uf.year())?;
    if com_total {
        // I08-140, I08-141 e I08-144 (327, 1179 e 328): CFOP x finalidade pela Tabela de CFOP (o `conferir` as lista a parte)
        nfce::primeira(cfop_devolucao::regras(n))?;
        nfce::primeira(regras::cred_pres_pela_emissao(n))?;
    }
    ide::codigos(n)?;
    ide(&mut x, n, &chave, &uf)?;
    emit(&mut x, n)?;
    dest(&mut x, n)?;
    // XSD: depois do dest, antes do autXML
    local(&mut x, "retirada", n.retirada.as_ref(), n.remover_acento)?;
    local(&mut x, "entrega", n.entrega.as_ref(), n.remover_acento)?;
    let tem_ibscbs = n.itens.iter().any(|i| i.ibscbs.is_some());
    let mut com_ref_item = false;
    for (i, it) in n.itens.iter().enumerate() {
        com_ref_item |= !refs_do_item(it, &format!("item {}: ", i + 1))?.is_empty();
    }
    if tem_ibscbs && com_ref_item && !n.refs_nfe.is_empty() {
        return Err(erro_r(
            "referenciamento na nota (NFref) E no item (DFeReferenciado) ao mesmo tempo (VC02-05)",
            "NFref",
            "1010",
        ));
    }
    let tem_rtc = tem_ibscbs || n.itens.iter().any(|i| i.seletivo.is_some());
    let mut ac = Ac::default();
    for (i, it) in n.itens.iter().enumerate() {
        seletivo::conferir(n, it, &format!("item {}: ", i + 1), emissao_uf.date_naive())?;
        det(
            &mut x,
            n,
            i + 1,
            it,
            &mut ac,
            tem_rtc,
            // ano de regime da reforma: 2026 tambem no periodo de testes estendido
            crate::reforma::calendario::ano_da_reforma_em(emissao_uf.date_naive()),
            regime,
        )?;
    }
    let totais = total(&mut x, n, &ac, &uf)?;
    transp(&mut x, n)?;
    cobr(&mut x, n)?;
    pag(&mut x, n)?;
    inf_intermed(&mut x, n)?;
    inf_adic(&mut x, n, &totais)?;
    exporta(&mut x, n)?;
    compra(&mut x, n)?;
    resp_tec(&mut x, n, &chave)?;
    x.0.push_str("</infNFe></NFe>");
    if com_total {
        // no fim: o ente comprador trocado, por exemplo, tem recusa propria no item, que diz mais que a da aliquota
        nfce::primeira(regras::aliquota_pela_emissao(n)?)?;
        nfce::primeira(regras::mono_pela_emissao(n))?;
        nfce::primeira(nfce::regras_do_total(
            n,
            totais.get("vNF").map_or("", String::as_str),
        ))?;
    }
    Ok(Montada {
        xml: x.0,
        chave,
        totais,
        avisos: avisos::avisos(n),
    })
}

#[cfg(test)]
mod testes {
    use super::*;

    /// Toda chave de calendario que a montagem consulta existe na tabela de `nfe::vigencias`.
    #[test]
    fn as_chaves_de_vigencia_existem() {
        for chave in [
            "pl_010h",
            "pl_010i",
            "nt2025_002.v1_60",
            "nt2025_002.v1_60_onda2",
            "nt2025_002.v1_60_onda3",
            "nt2026_008.nb01_30",
            "nt2025_002.v1_53",
            "nt2025_002.vc02_14",
            "nt2025_002.vc02_40",
            "nt2026_002.vc02_04_tpimp6",
            "nt2026_002.v1_11_adiadas",
            "nt2026_013.campos",
        ] {
            assert!(vigencias::buscar(chave).is_some(), "{chave}");
        }
    }
}
