// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A correcao da NFC-e off-line que a SEFAZ recusou. O consumidor ja levou o cupom com a chave dela, entao nao ha outra
//! nota a emitir: o Ajuste SINIEF 19/16, clausula decima primeira, paragrafo 1, inciso III, alinea "a", manda gerar de novo o
//! arquivo com a MESMA numeracao e serie, sanando a irregularidade, sem alterar o que determina o valor do imposto, o
//! destinatario nem a data de emissao; e a alinea "c", imprimir de novo o DANFE NFC-e da nota autorizada.
//!
//! Aqui mora o que nela nao pode mudar; o caminho, o mesmo da NF-e em EPEC, esta em `nfe::correcao`.

use crate::erro::Erro;
use crate::nfe::correcao::Corrigida;
use crate::notas::nfe::Registro;
use rustnf::nfe::{Decimal, Nfe};

/// A nota nova e' a mesma venda: a mesma chave, o mesmo consumidor e o mesmo valor, item a item (quantidade, preco e
/// desconto) e no ICMS (base e imposto).
///
/// # Errors
///
/// [`Erro::Recusa`] com o que mudou.
pub(crate) fn conferir_a_correcao(c: &Corrigida, nova: &Registro, lida: &Nfe) -> Result<(), Erro> {
    let antes = &c.registro;
    let nota = format!(
        "a NFC-e {} (serie {}) ja foi entregue ao consumidor",
        antes.numero, antes.serie
    );
    if let Some((de, para)) = o_total_que_mudou(&c.lida, lida) {
        return Err(Erro::recusa(
            "itens",
            format!(
                "{nota} com o valor de R$ {}, e o pedido corrigido soma R$ {}: a correcao nao muda o valor da venda \
                 (Ajuste SINIEF 19/16, clausula 11, par. 1, III, a)",
                de.to_string().replace('.', ","),
                para.to_string().replace('.', ",")
            ),
        ));
    }
    if let Some(mudou) = o_que_mudou_no_valor(&c.lida, lida) {
        return Err(Erro::recusa(
            "itens",
            format!(
                "{nota}, e o pedido corrigido muda {mudou}: a correcao nao muda o que determina o valor do imposto (Ajuste \
                 SINIEF 19/16, clausula 11, par. 1, III, a). Se o erro esta nisso, fale com o contador"
            ),
        ));
    }
    if nova.destinatario_documento != antes.destinatario_documento {
        return Err(Erro::recusa(
            "dest.documento",
            format!(
                "{nota}: a correcao nao muda o consumidor identificado nela (Ajuste SINIEF 19/16, clausula 11, par. 1, \
                 III, a)"
            ),
        ));
    }
    if nova.chave != antes.chave {
        return Err(Erro::recusa(
            "chNFe",
            format!(
                "{nota} com a chave {}, e o emitente ou a UF de agora dariam outra: a correcao sai com a MESMA chave",
                antes.chave
            ),
        ));
    }
    Ok(())
}

/// O total de antes e o do pedido corrigido, se mudou: o que o consumidor pagou (com o IBS, a CBS e o Imposto Seletivo) ou, com
/// ele igual, o `vNF`, que nao os tem.
fn o_total_que_mudou(antes: &Nfe, nova: &Nfe) -> Option<(Decimal, Decimal)> {
    let pago = (antes.total.da_nota(), nova.total.da_nota());
    let sem_tributos = (antes.total.v("vNF"), nova.total.v("vNF"));
    [pago, sem_tributos]
        .into_iter()
        .find(|(de, para)| de != para)
}

/// O que o pedido corrigido muda no valor da venda, com o total igual; `None` = nada. A ordem dos itens nao conta.
fn o_que_mudou_no_valor(antes: &Nfe, nova: &Nfe) -> Option<&'static str> {
    let itens = |n: &Nfe| -> Vec<_> {
        n.itens
            .iter()
            .map(|i| {
                (
                    i.valor_produto,
                    i.quantidade,
                    i.desconto.unwrap_or(Decimal::ZERO),
                )
            })
            .collect()
    };
    // o caixa rateia o desconto e da' os centavos que sobram aos primeiros itens: na outra ordem, um centavo muda de item
    let centavo = Decimal::ler("0.01");
    let quase = |a: Decimal, b: Decimal| Some(a.menos(b)) == centavo || Some(b.menos(a)) == centavo;
    let mut restam = itens(nova);
    let todos = itens(antes).iter().all(|a| {
        let achado = restam.iter().position(|b| a == b).or_else(|| {
            restam
                .iter()
                .position(|b| (a.0, a.1) == (b.0, b.1) && quase(a.2, b.2))
        });
        achado.map(|i| restam.swap_remove(i)).is_some()
    });
    if !todos || !restam.is_empty() {
        return Some("a quantidade, o preco ou o desconto de um item");
    }
    let total = |n: &Nfe, tag: &str| {
        n.total
            .icms_tot
            .as_ref()
            .map_or(Decimal::ZERO, |t| t.valor(tag))
    };
    if total(antes, "vDesc") != total(nova, "vDesc") {
        return Some("o desconto");
    }
    let icms =
        |n: &Nfe| ["vBC", "vICMS", "vFCP", "vBCST", "vST", "vFCPST"].map(|tag| total(n, tag));
    (icms(antes) != icms(nova)).then_some("a base ou o valor do ICMS")
}

#[cfg(test)]
mod testes {
    use super::*;

    /// O minimo de uma NFC-e com dois itens e ICMS, com uma troca.
    fn nota(de: &str, para: &str) -> Nfe {
        let xml = r#"<NFe xmlns="http://www.portalfiscal.inf.br/nfe"><infNFe versao="4.00" Id="NFe35261011222333000181650010000000011234567015"><ide><cUF>35</cUF><cNF>23456701</cNF><mod>65</mod><serie>1</serie><nNF>1</nNF><tpAmb>2</tpAmb></ide><emit><CNPJ>11222333000181</CNPJ></emit><det nItem="1"><prod><cProd>1</cProd><qCom>2.0000</qCom><vUnCom>10.00</vUnCom><vProd>20.00</vProd></prod></det><det nItem="2"><prod><cProd>2</cProd><qCom>1.0000</qCom><vUnCom>5.00</vUnCom><vProd>5.00</vProd></prod></det><total><ICMSTot><vBC>25.00</vBC><vICMS>4.50</vICMS><vDesc>0.01</vDesc><vNF>25.00</vNF></ICMSTot></total></infNFe></NFe>"#;
        assert!(xml.contains(de), "{de}");
        rustnf::nfe::ler(xml.replace(de, para).as_bytes()).unwrap()
    }

    /// A classificacao do IBS/CBS trocada muda o que o consumidor pagou, com o `vNF` igual; e o contrario tambem se recusa.
    #[test]
    fn o_total_pago_e_o_vnf_nao_mudam() {
        let com = |vnf: &str, total: Option<&str>| {
            let tot = total.map_or(String::new(), |t| format!("<vNFTot>{t}</vNFTot>"));
            nota(
                "<vNF>25.00</vNF></ICMSTot>",
                &format!("<vNF>{vnf}</vNF></ICMSTot>{tot}"),
            )
        };
        let mudou = |a: &Nfe, b: &Nfe| {
            o_total_que_mudou(a, b).map(|(de, para)| (de.to_string(), para.to_string()))
        };
        let par = |de: &str, para: &str| Some((de.to_string(), para.to_string()));
        let antes = com("25.00", Some("27.15"));
        assert_eq!(mudou(&antes, &antes.clone()), None);
        assert_eq!(
            mudou(&antes, &com("25.00", Some("25.00"))),
            par("27.15", "25.00")
        );
        assert_eq!(
            mudou(&antes, &com("24.00", Some("27.15"))),
            par("25.00", "24.00")
        );
        // a nota sem o vNFTot, e a de 2026, em que ele e' igual ao vNF
        assert_eq!(
            mudou(&com("25.00", None), &com("25.00", Some("25.00"))),
            None
        );
        assert_eq!(
            mudou(&com("25.00", None), &com("24.00", None)),
            par("25.00", "24.00")
        );
    }

    #[test]
    fn com_o_mesmo_total_a_quantidade_o_preco_e_o_icms_nao_mudam() {
        let antes = nota("<cProd>1<", "<cProd>1<");
        // o codigo (e o NCM, o CFOP...) se corrige; a ordem dos itens e o jeito de escrever o numero nao contam
        assert_eq!(
            o_que_mudou_no_valor(&antes, &nota("<cProd>1<", "<cProd>9<")),
            None
        );
        assert_eq!(o_que_mudou_no_valor(&antes, &nota("2.0000", "2")), None);
        let mut trocados = antes.clone();
        trocados.itens.reverse();
        assert_eq!(o_que_mudou_no_valor(&antes, &trocados), None);
        for (de, para, o_que) in [
            ("<qCom>2.0000", "<qCom>4.0000", "quantidade"),
            ("<vDesc>0.01", "<vDesc>0.02", "desconto"),
            ("<vBC>25.00", "<vBC>20.00", "ICMS"),
            ("<vICMS>4.50", "<vICMS>3.00", "ICMS"),
        ] {
            let mudou = o_que_mudou_no_valor(&antes, &nota(de, para)).unwrap();
            assert!(mudou.contains(o_que), "{para}: {mudou}");
        }
        // o centavo do rateio pode mudar de item; mais que ele, nao
        let com = |a: &str, b: &str| {
            let mut n = antes.clone();
            n.itens[0].desconto = Decimal::ler(a);
            n.itens[1].desconto = Decimal::ler(b);
            n
        };
        assert_eq!(
            o_que_mudou_no_valor(&com("0.01", "0.00"), &com("0.00", "0.01")),
            None
        );
        for b in [com("0.00", "5.00"), com("4.98", "0.02")] {
            let mudou = o_que_mudou_no_valor(&com("5.00", "0.00"), &b).unwrap();
            assert!(mudou.contains("item"), "{mudou}");
        }
        let mut a_menos = antes.clone();
        a_menos.itens.pop();
        assert!(o_que_mudou_no_valor(&antes, &a_menos).is_some());
        assert!(o_que_mudou_no_valor(&a_menos, &antes).is_some());
    }
}
