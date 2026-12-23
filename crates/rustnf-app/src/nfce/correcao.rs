// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A correcao da NFC-e off-line que a SEFAZ recusou. O consumidor ja levou o cupom com a chave dela, entao nao ha outra
//! nota a emitir: o Ajuste SINIEF 19/16, clausula decima primeira, paragrafo 1, inciso III, alinea "a", manda gerar de novo o
//! arquivo com a MESMA numeracao e serie, sanando a irregularidade, sem alterar o que determina o valor do imposto, o
//! destinatario nem a data de emissao; e a alinea "c", imprimir de novo o DANFE NFC-e da nota autorizada.
//!
//! Quem pede a correcao e' o pedido que traz o `numero` (e a `serie`) da nota recusada. A chave, a data e a entrada em
//! contingencia saem da nota guardada, nunca do pedido.

use serde_json::{json, Map, Value};

use crate::config::ausente;
use crate::erro::Erro;
use crate::nfe::{
    ambiente_do_pedido, nome_do_ambiente, numero_do_pedido, serie_do_pedido, Contexto,
};
use crate::notas::nfe::{ambiente_de, Ocupante, Registro, Situacao, VezDaOffline};
use rustnf::nfe::sefaz::Transporte;
use rustnf::nfe::{Decimal, Nfe};

/// A nota off-line que esta sendo corrigida: a linha e o XML de antes (voltam para a pasta se a correcao nao se completa).
#[derive(Debug)]
pub(crate) struct Corrigida {
    /// A linha do indice, com a recusa.
    pub(crate) registro: Registro,
    /// A NFC-e assinada que o consumidor levou.
    pub(crate) assinada: String,
    /// O que ela diz, lido.
    lida: Box<Nfe>,
    /// Segura ate' o fim do envio: outra correcao, ou a retomada, mandaria a SEFAZ outro XML com a mesma chave.
    _vez: VezDaOffline,
}

impl Corrigida {
    /// A nota nova e' a mesma venda: a mesma chave, o mesmo consumidor e o mesmo valor, item a item (quantidade, preco e
    /// desconto) e no ICMS (base e imposto).
    ///
    /// # Errors
    ///
    /// [`Erro::Recusa`] com o que mudou.
    pub(crate) fn conferir(&self, nova: &Registro, lida: &Nfe) -> Result<(), Erro> {
        let antes = &self.registro;
        let nota = format!(
            "a NFC-e {} (serie {}) ja foi entregue ao consumidor",
            antes.numero, antes.serie
        );
        if nova.valor != antes.valor {
            return Err(Erro::recusa(
                "itens",
                format!(
                    "{nota} com o valor de R$ {}, e o pedido corrigido soma R$ {}: a correcao nao muda o valor da venda \
                     (Ajuste SINIEF 19/16, clausula 11, par. 1, III, a)",
                    antes.valor.replace('.', ","),
                    nova.valor.replace('.', ",")
                ),
            ));
        }
        if let Some(mudou) = o_que_mudou_no_valor(&self.lida, lida) {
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

/// O pedido e' a correcao de uma off-line recusada? Entao poe nele o que a nota de antes fixou (codigo, data, contingencia)
/// e a devolve. `None` = emissao comum: sem `numero`, ou com o numero que nao e' de uma off-line recusada.
pub(super) fn preparar<T: Transporte>(
    ctx: &Contexto<'_, T>,
    pedido: &mut Map<String, Value>,
) -> Result<Option<Corrigida>, Erro> {
    let (Some(notas), numero) = (ctx.notas, numero_do_pedido(pedido)) else {
        return Ok(None);
    };
    if numero == 0 {
        return Ok(None);
    }
    let serie = if ausente(pedido, "serie") {
        ctx.config.nfe.serie.clone()
    } else {
        serie_do_pedido(pedido.get("serie"))
    };
    let ambiente = ambiente_do_pedido(pedido.get("tp_amb"), ctx.config);
    let Some(Ocupante::Nota(chave, Situacao::Pendente)) =
        notas.ocupante(ambiente, &serie, numero)?
    else {
        return Ok(None);
    };
    if !notas.registro(&chave)?.corrigivel() {
        return Ok(None);
    }
    let vez = notas.vez_da_offline()?;
    // lida de novo com a vez na mao: quem a segurava antes pode ter corrigido ou transmitido a nota
    let registro = notas.registro(&chave)?;
    if !registro.corrigivel() {
        return Ok(None);
    }
    let sem_xml = || {
        Erro::Conflito(format!(
            "a NFC-e {numero} da serie {serie} foi recusada, mas o XML dela nao esta na pasta de notas: sem ele nao ha como \
             corrigi-la com a mesma chave"
        ))
    };
    let assinada = notas.ler_assinada(&chave)?.ok_or_else(sem_xml)?;
    let lida = rustnf::nfe::ler(assinada.as_bytes()).map_err(|_| sem_xml())?;
    let (Some(emissao), Some(entrada)) = (&lida.ide.emissao, &lida.ide.contingencia_em) else {
        return Err(sem_xml());
    };
    // CALADO-OK: o cNF que nao le vira a recusa que diz que o XML guardado nao serve
    let codigo: i64 = lida.ide.cnf.parse().map_err(|_| sem_xml())?;
    let emissao = json!(emissao.0.to_rfc3339());
    if !ausente(pedido, "emissao") && !mesma_data(pedido.get("emissao"), &emissao) {
        return Err(Erro::recusa(
            "dhEmi",
            "a correcao da NFC-e recusada nao muda a data de emissao: tire o campo emissao do pedido (Ajuste SINIEF 19/16, \
             clausula 11, par. 1, III, a)",
        ));
    }
    pedido.insert("serie".into(), json!(registro.serie));
    pedido.insert("codigo".into(), json!(codigo));
    pedido.insert("emissao".into(), emissao);
    pedido.insert("tp_emis".into(), json!(9));
    pedido.insert("dh_cont".into(), json!(entrada.0.to_rfc3339()));
    pedido.insert("x_just".into(), json!(lida.ide.contingencia_justificativa));
    Ok(Some(Corrigida {
        registro,
        assinada,
        lida: Box::new(lida),
        _vez: vez,
    }))
}

/// Por que a nota `chave`, que a tela quer corrigir, nao se corrige agora.
pub(super) fn por_que_nao<T: Transporte>(
    ctx: &Contexto<'_, T>,
    pedido: &Map<String, Value>,
    chave: &str,
) -> Result<Erro, Erro> {
    let r = ctx.pasta()?.registro(chave)?;
    let nota = format!("a NFC-e {} (serie {})", r.numero, r.serie);
    let (dela, agora) = (
        ambiente_de(&r.ambiente),
        ambiente_do_pedido(pedido.get("tp_amb"), ctx.config),
    );
    Ok(Erro::recusa(
        "chNFe",
        if dela != agora {
            format!(
                "{nota} e' de {}, e a configuracao esta em {}: volte ao ambiente dela para corrigi-la",
                nome_do_ambiente(dela),
                nome_do_ambiente(agora)
            )
        } else if r.corrigivel() {
            format!("o pedido nao e' o da correcao: {nota} tem de ir com o numero e a serie dela")
        } else {
            format!(
                "{nota} nao espera mais correcao (situacao {}): nada foi enviado",
                r.situacao.texto()
            )
        },
    ))
}

fn mesma_data(a: Option<&Value>, b: &Value) -> bool {
    let instante = |v: &Value| {
        v.as_str()
            .and_then(|t| chrono::DateTime::parse_from_rfc3339(t.trim()).ok())
    };
    a.and_then(instante).is_some_and(|x| instante(b) == Some(x))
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
