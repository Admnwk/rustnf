// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A NFC-e na aplicacao: numeracao propria, CSC, emissao nos quatro desfechos, retomada, contingencia off-line, aviso de
//! prazo do cancelamento e o aviso "ao fechar o caixa". Transporte de teste: nenhum teste toca a rede, o cofre real nem a
//! configuracao do usuario.

use std::path::Path;

use chrono::Duration;
use serde_json::{json, Value};

use super::danfce::{self, Pedido};
use super::{
    aviso_de_fechamento, aviso_de_prazo, corrigir, emitir, erro_de_fechamento, listar_pendentes,
    opcoes_qr, Emissao, Modo, Prazo,
};
use crate::cofre::{Cofre, CofreEmMemoria};
use crate::config::Config;
use crate::nfe::testes_comuns::{
    agora, cliente, config_com, consulta, envio, evento, ok, pedido, ret_status, tempo, Gravador,
    Resp, AUT, CON, EVT, HOM, NPROT, STA,
};
use crate::nfe::{self, Contexto};
use crate::notas::nfe::{NotasNfe, Situacao};
use crate::segredo::Segredo;
use crate::testes_comuns::PastaTemporaria;

/// O valor do CSC dos testes: ficticio, so' para procurar vazamento.
const CSC_TESTE: &str = "ZZTESTECSC0123456789ABCDEF000000";

/// Tudo de um teste da NFC-e: pasta, configuracao (vista pela NFC-e), certificado, pastas dos dois modelos, cliente de teste.
struct C65 {
    pasta: PastaTemporaria,
    config: Config,
    certificado: rustnf::assinatura::cert_a1::Certificado,
    notas: NotasNfe,
    notas55: NotasNfe,
    cliente: rustnf::nfe::sefaz::ClienteSefaz<Gravador>,
    gravador: Gravador,
    cofre: CofreEmMemoria,
}

impl C65 {
    fn novo(rotulo: &str, extra: &str, roteiro: Vec<(&'static str, Resp)>) -> Self {
        let pasta = PastaTemporaria::nova(rotulo);
        let config = config_com(&pasta, extra).como_nfce();
        let raiz = pasta.caminho().join("notas");
        let gravador = Gravador::novo(roteiro);
        Self {
            cliente: cliente(&config, gravador.clone()),
            certificado: crate::nfe::testes_comuns::certificado(),
            notas: NotasNfe::abrir_nfce(&raiz).unwrap(),
            notas55: NotasNfe::abrir(&raiz).unwrap(),
            config,
            gravador,
            cofre: CofreEmMemoria::novo(),
            pasta,
        }
    }

    fn ctx(&self) -> Contexto<'_, Gravador> {
        Contexto::novo(
            &self.cliente,
            &self.certificado,
            &self.config,
            Some(&self.notas),
        )
        .com_agora(agora())
        .com_qr(opcoes_qr(&self.cofre, &self.config).unwrap())
    }

    fn ctx55(&self) -> Contexto<'_, Gravador> {
        Contexto::novo(
            &self.cliente,
            &self.certificado,
            &self.config,
            Some(&self.notas55),
        )
        .com_agora(agora())
    }

    fn depois(&self, s: i64) -> Contexto<'_, Gravador> {
        self.ctx().com_agora(agora() + Duration::seconds(s))
    }

    fn roteiro(&self, r: Vec<(&'static str, Resp)>) {
        self.gravador.programar(r);
    }
}

/// O pedido da NFC-e: o da NF-e sem destinatario.
fn pedido65() -> Value {
    let mut p = pedido();
    p.as_object_mut().unwrap().remove("dest");
    p
}

fn todos_os_arquivos(dir: &Path, saida: &mut Vec<std::path::PathBuf>) {
    for e in std::fs::read_dir(dir).unwrap() {
        let p = e.unwrap().path();
        if p.is_dir() {
            todos_os_arquivos(&p, saida);
        } else {
            saida.push(p);
        }
    }
}

fn enviada(e: &Emissao) -> &nfe::Emitida {
    match e {
        Emissao::Enviada(x) => x,
        Emissao::Offline(_) => panic!("era para ter ido a SEFAZ"),
    }
}

fn pedido65_com_modelo(m: u32) -> Value {
    let mut p = pedido65();
    p["modelo"] = json!(m);
    p
}

#[tokio::test]
async fn a_numeracao_do_65_e_separada_da_do_55_na_mesma_pasta() {
    let c = C65::novo(
        "nfce-mista",
        "",
        vec![
            (AUT, envio("100", "Autorizado o uso da NF-e", NPROT)),
            (AUT, envio("100", "Autorizado o uso da NF-e", NPROT)),
            (AUT, envio("100", "Autorizado o uso da NF-e", NPROT)),
        ],
    );
    let n55 = nfe::emitir(&c.ctx55(), pedido(), true).await.unwrap();
    assert_eq!((n55.serie.as_str(), n55.numero), ("1", 1));
    let indice55 = std::fs::read(c.pasta.caminho().join("notas/nfe/indice.json")).unwrap();

    // a serie 1 do 65 comeca em 1 mesmo com a serie 1 do 55 ja em 1
    let n65 = emitir(&c.ctx(), pedido65(), true, Modo::Normal)
        .await
        .unwrap();
    let e65 = enviada(&n65);
    assert_eq!((e65.serie.as_str(), e65.numero), ("1", 1));
    assert_ne!(e65.chave, n55.chave);
    assert_eq!(&e65.chave[20..22], "65");
    let n65b = emitir(&c.ctx(), pedido65(), true, Modo::Normal)
        .await
        .unwrap();
    assert_eq!(enviada(&n65b).numero, 2);

    assert_eq!(c.notas.proximo_numero(HOM, "1").unwrap(), 3);
    assert_eq!(c.notas55.proximo_numero(HOM, "1").unwrap(), 2);
    // o 65 nao encosta no que o 55 guardou
    let raiz = c.pasta.caminho().join("notas");
    assert_eq!(
        std::fs::read(raiz.join("nfe/indice.json")).unwrap(),
        indice55
    );
    assert!(raiz.join("nfce/indice.json").is_file());
    assert_eq!(c.notas55.listar().unwrap().len(), 1);
    assert_eq!(c.notas.listar().unwrap().len(), 2);
    // cada pasta so' aceita a chave do seu modelo
    assert!(c.notas.registro(&n55.chave).is_err());
    assert!(c.notas55.registro(&e65.chave).is_err());
    // e o pedido do modelo errado e' recusado em palavras
    let erro = nfe::emitir(&c.ctx55(), pedido65_com_modelo(65), true)
        .await
        .unwrap_err();
    assert!(erro.to_string().contains("rustnf nfce"), "{erro}");
}

#[test]
fn pasta_antiga_so_com_o_55_le_e_numera_igual_e_o_indice_nao_ganha_campos() {
    let pasta = PastaTemporaria::nova("nfce-antiga");
    let raiz = pasta.caminho().join("notas");
    std::fs::create_dir_all(raiz.join("nfe")).unwrap();
    // exatamente o que a versao anterior gravava: sem os campos da NFC-e
    let chave = "35261011222333000181550010000000411123456705";
    let antigo = format!(
        "{{\n  \"versao\": 1,\n  \"notas\": [\n    {{\n      \"chave\": \"{chave}\",\n      \"serie\": \"1\",\n      \"numero\": \"41\",\n      \"emissao\": \"2026-10-03T09:00:00-03:00\",\n      \"valor\": \"31.80\",\n      \"ambiente\": \"homologacao\",\n      \"situacao\": \"autorizada\",\n      \"protocolo\": \"{NPROT}\",\n      \"cstat\": \"100\",\n      \"destinatario_documento\": \"\",\n      \"destinatario_nome\": \"\",\n      \"protocolo_epec\": \"\",\n      \"desde\": 0,\n      \"tentativas\": 0,\n      \"ultima\": null,\n      \"eventos\": []\n    }}\n  ],\n  \"inutilizacoes\": []\n}}\n"
    );
    std::fs::write(raiz.join("nfe/indice.json"), &antigo).unwrap();
    std::fs::write(
        raiz.join("nfe/estado.json"),
        "{\"versao\":1,\"series\":{\"1\":41},\"bases\":{}}",
    )
    .unwrap();
    let antes_estado = std::fs::read(raiz.join("nfe/estado.json")).unwrap();

    let n55 = NotasNfe::abrir(&raiz).unwrap();
    assert_eq!(n55.proximo_numero(HOM, "1").unwrap(), 42);
    let lista = n55.listar().unwrap();
    assert_eq!((lista.len(), lista[0].numero.as_str()), (1, "41"));
    let json = serde_json::to_value(&lista).unwrap();
    for novo in ["offline", "prazo", "recusa"] {
        assert!(
            json[0].get(novo).is_none(),
            "a saida do 55 nao pode ganhar {novo}"
        );
    }
    // abrir a pasta da NFC-e nao muda nada do 55; ela comeca do 1
    let n65 = NotasNfe::abrir_nfce(&raiz).unwrap();
    assert_eq!(n65.proximo_numero(HOM, "1").unwrap(), 1);
    assert_eq!(
        std::fs::read_to_string(raiz.join("nfe/indice.json")).unwrap(),
        antigo
    );
    assert_eq!(
        std::fs::read(raiz.join("nfe/estado.json")).unwrap(),
        antes_estado
    );
}

#[test]
fn o_65_sem_csc_na_versao_2_recusa_antes_de_numerar() {
    let c = C65::novo(
        "nfce-v2-sem-csc",
        "[nfce]\nqr_versao = 2\nid_csc = \"1\"\n",
        vec![],
    );
    let erro = opcoes_qr(&c.cofre, &c.config).unwrap_err();
    assert!(erro.to_string().contains("nfce csc guardar"), "{erro}");
    // nada foi numerado nem gravado
    assert!(!c.pasta.caminho().join("notas/nfce/indice.json").exists());
    assert_eq!(c.notas.proximo_numero(HOM, "1").unwrap(), 1);
}

#[tokio::test]
async fn o_csc_nunca_aparece_no_json_no_debug_nem_em_arquivo_da_pasta() {
    let c = C65::novo(
        "nfce-csc-vaza",
        "[nfce]\nqr_versao = 2\nid_csc = \"1\"\n",
        vec![(AUT, envio("100", "Autorizado o uso da NF-e", NPROT))],
    );
    crate::nfce::csc::guardar(&c.cofre, &c.config, &Segredo::novo(CSC_TESTE.into())).unwrap();
    let ctx = c.ctx();
    assert!(!format!("{:?}", ctx.qr).contains(CSC_TESTE));
    let e = emitir(&ctx, pedido65(), true, Modo::Normal).await.unwrap();
    assert_eq!(enviada(&e).situacao, Some(Situacao::Autorizada));
    assert!(!e.para_json().to_string().contains(CSC_TESTE));
    assert!(!format!("{e:?}").contains(CSC_TESTE));
    // o QR Code v2 leva o idCSC e o hash, nunca o valor
    let xml = c.notas.ler_xml(e.chave()).unwrap();
    assert!(xml.contains("|2|2|1|"), "QR Code v2 com idCSC 1");
    // nenhum arquivo da pasta temporaria (notas, indice, estado) tem o CSC
    let mut arquivos = Vec::new();
    todos_os_arquivos(c.pasta.caminho(), &mut arquivos);
    assert!(arquivos.len() >= 3);
    for a in arquivos {
        let bytes = std::fs::read(&a).unwrap();
        assert!(
            !String::from_utf8_lossy(&bytes).contains(CSC_TESTE),
            "o CSC vazou em {a:?}"
        );
    }
}

#[tokio::test]
async fn autorizada_guarda_a_nota_gasta_o_numero_e_o_cupom_sai_em_pdf_e_escpos() {
    let c = C65::novo(
        "nfce-aut",
        "",
        vec![(AUT, envio("100", "Autorizado o uso da NF-e", NPROT))],
    );
    let e = emitir(&c.ctx(), pedido65(), true, Modo::Normal)
        .await
        .unwrap();
    let x = enviada(&e);
    assert_eq!(x.situacao, Some(Situacao::Autorizada));
    assert!(x.erro().is_none());
    assert_eq!(e.para_json()["offline"], false);
    assert!(c.notas.ler_xml(&x.chave).unwrap().contains("<qrCode>"));
    assert_eq!(c.notas.proximo_numero(HOM, "1").unwrap(), 2);

    let (xml, cancelada) = danfce::xml_da_pasta(&c.notas, &x.chave).unwrap();
    assert!(!cancelada);
    let op = danfce::opcoes(&c.config, Pedido::default(), false).unwrap();
    let cupom = danfce::pdf(&xml, &op).unwrap();
    assert!(cupom.bytes.starts_with(b"%PDF"));
    assert_eq!(cupom.aviso, None);
    let estreita = Pedido {
        largura: Some(58),
        ..Pedido::default()
    };
    let op58 = danfce::opcoes(&c.config, estreita, false).unwrap();
    assert_ne!(
        danfce::pdf(&xml, &op).unwrap(),
        danfce::pdf(&xml, &op58).unwrap()
    );
    assert!(!danfce::escpos(&xml, &op).unwrap().bytes.is_empty());
    // o vNFTot soma tributos que os itens nao mostram: os dois formatos avisam
    let soma = xml.replacen("</ICMSTot>", "</ICMSTot><vNFTot>99999.99</vNFTot>", 1);
    assert_ne!(soma, xml);
    let aviso = Some(crate::impresso::DANFCE_SEM_TRIBUTOS);
    assert_eq!(danfce::pdf(&soma, &op).unwrap().aviso, aviso);
    assert_eq!(danfce::escpos(&soma, &op).unwrap().aviso, aviso);
    let caminho = danfce::guardar(&c.notas, &x.chave, b"%PDF-1.4").unwrap();
    assert!(caminho.is_file());
    // colunas que a impressora nao tem
    let quarenta = Pedido {
        colunas: Some(40),
        ..Pedido::default()
    };
    assert!(danfce::opcoes(&c.config, quarenta, false).is_err());
    // tributos por item: o pedido manda; sem ele, [nfce].tributos_por_item (padrao: nao)
    assert!(!op.tributos_por_item);
    let mut config = c.config.clone();
    config.nfce.tributos_por_item = true;
    assert!(
        danfce::opcoes(&config, Pedido::default(), false)
            .unwrap()
            .tributos_por_item
    );
    for (pedido, config_liga, esperado) in [
        (Some(false), true, false),
        (Some(true), false, true),
        (None, false, false),
    ] {
        let mut config = c.config.clone();
        config.nfce.tributos_por_item = config_liga;
        let p = Pedido {
            tributos_por_item: pedido,
            ..Pedido::default()
        };
        assert_eq!(
            danfce::opcoes(&config, p, false).unwrap().tributos_por_item,
            esperado,
            "{pedido:?} {config_liga}"
        );
    }
}

#[tokio::test]
async fn rejeitada_nao_gasta_o_numero_e_denegada_gasta() {
    let c = C65::novo(
        "nfce-rej",
        "",
        vec![(
            AUT,
            envio("225", "Rejeicao: Falha no Schema XML do lote de NFe", ""),
        )],
    );
    let e = emitir(&c.ctx(), pedido65(), true, Modo::Normal)
        .await
        .unwrap();
    assert_eq!(enviada(&e).situacao, None);
    assert!(e.erro().is_some());
    assert!(c.notas.listar().unwrap().is_empty());
    assert_eq!(c.notas.proximo_numero(HOM, "1").unwrap(), 1);

    c.roteiro(vec![(AUT, envio("110", "Uso Denegado", NPROT))]);
    let d = emitir(&c.ctx(), pedido65(), true, Modo::Normal)
        .await
        .unwrap();
    assert_eq!(enviada(&d).situacao, Some(Situacao::Denegada));
    assert_eq!(c.notas.proximo_numero(HOM, "1").unwrap(), 2);
}

#[tokio::test]
async fn sem_resposta_fica_pendente_e_a_retomada_fecha_a_mesma_chave() {
    let c = C65::novo("nfce-retoma", "", vec![(AUT, tempo()), (CON, tempo())]);
    let e = emitir(&c.ctx(), pedido65(), true, Modo::Normal)
        .await
        .unwrap();
    let chave = e.chave().to_string();
    assert_eq!(enviada(&e).situacao, Some(Situacao::Pendente));
    let lista = listar_pendentes(&c.notas, agora()).unwrap();
    assert_eq!((lista.len(), lista[0].prazo), (1, Prazo::Sem));
    assert!(lista[0].frase().contains("PODE ter sido autorizada"));

    c.roteiro(vec![(
        CON,
        consulta("100", "Autorizado o uso da NF-e", NPROT),
    )]);
    let feitos = nfe::retomar(&c.depois(5)).await.unwrap();
    assert_eq!(
        (feitos[0].chave.as_str(), feitos[0].status),
        (chave.as_str(), "autorizada")
    );
    assert_eq!(c.notas.listar().unwrap().len(), 1, "nao nasceu outra nota");
    assert!(listar_pendentes(&c.notas, agora()).unwrap().is_empty());
    assert!(c.notas.ler_xml(&chave).unwrap().contains("<nfeProc"));
}

#[tokio::test]
async fn offline_grava_pendente_com_o_prazo_e_a_retomada_transmite() {
    let c = C65::novo("nfce-offline", "", vec![]);
    let e = emitir(&c.ctx(), pedido65(), true, Modo::Offline)
        .await
        .unwrap();
    let Emissao::Offline(g) = &e else {
        panic!("era para ficar off-line")
    };
    // 03/10/2026 e' sabado: o primeiro dia util depois e' segunda, 05/10, ate 23:59
    assert_eq!(g.prazo, "05/10/2026 23:59");
    assert!(g.frase().contains("NAO foi enviada"));
    assert_eq!(
        c.gravador.servicos().len(),
        0,
        "off-line nao fala com a SEFAZ"
    );
    let r = c.notas.registro(&g.chave).unwrap();
    assert_eq!(r.situacao, Situacao::Pendente);
    assert!(r.offline && r.prazo.is_some());
    let xml = c.notas.ler_xml(&g.chave).unwrap();
    assert!(xml.contains("<tpEmis>9</tpEmis>") && xml.contains("<dhCont>"));
    assert_eq!(&g.chave[34..35], "9", "o tpEmis 9 vai na chave");
    // o cupom da off-line sai, com a via do estabelecimento
    let (texto, _) = danfce::xml_da_pasta(&c.notas, &g.chave).unwrap();
    for via in [false, true] {
        let p = Pedido {
            via_estabelecimento: via,
            ..Pedido::default()
        };
        let op = danfce::opcoes(&c.config, p, false).unwrap();
        assert!(danfce::pdf(&texto, &op).unwrap().bytes.starts_with(b"%PDF"));
    }

    // a retomada consulta a chave (nao consta) e transmite a MESMA nota
    c.roteiro(vec![
        (
            CON,
            consulta(
                "217",
                "Rejeicao: NF-e nao consta na base de dados da SEFAZ",
                "",
            ),
        ),
        (AUT, envio("100", "Autorizado o uso da NF-e", NPROT)),
    ]);
    let feitos = nfe::retomar(&c.depois(5)).await.unwrap();
    assert_eq!(
        (feitos[0].status, feitos[0].situacao),
        ("autorizada", Some(Situacao::Autorizada))
    );
    assert_eq!(
        c.notas.registro(&g.chave).unwrap().situacao,
        Situacao::Autorizada
    );
    assert_eq!(c.notas.listar().unwrap().len(), 1);
}

#[tokio::test]
async fn offline_recusada_pela_sefaz_segue_pendente_com_a_recusa_a_vista() {
    let c = C65::novo("nfce-offline-rej", "", vec![]);
    let e = emitir(&c.ctx(), pedido65(), true, Modo::Offline)
        .await
        .unwrap();
    c.roteiro(vec![
        (
            CON,
            consulta(
                "217",
                "Rejeicao: NF-e nao consta na base de dados da SEFAZ",
                "",
            ),
        ),
        (
            AUT,
            envio("225", "Rejeicao: Falha no Schema XML do lote de NFe", ""),
        ),
    ]);
    let feitos = nfe::retomar(&c.depois(5)).await.unwrap();
    assert_eq!(feitos[0].situacao, Some(Situacao::Pendente));
    let r = c.notas.registro(e.chave()).unwrap();
    assert!(r.recusa.contains("225"), "{}", r.recusa);
    assert_eq!(
        c.notas.proximo_numero(HOM, "1").unwrap(),
        2,
        "o numero ja foi entregue ao consumidor"
    );
    let p = &listar_pendentes(&c.notas, agora()).unwrap()[0];
    assert!(p.destaque() && p.frase().contains("RECUSOU") && p.frase().contains(e.chave()));
}

#[tokio::test]
async fn sefaz_fora_do_ar_antes_de_enviar_emite_off_line_e_no_ar_envia() {
    let c = C65::novo("nfce-auto", "", vec![(STA, tempo())]);
    let e = emitir(&c.ctx(), pedido65(), true, Modo::OfflineSeNecessario)
        .await
        .unwrap();
    assert!(matches!(e, Emissao::Offline(_)));
    assert_eq!(c.gravador.servicos(), vec![STA]);

    c.roteiro(vec![
        (STA, ok(STA, &ret_status("107", "Servico em Operacao"))),
        (AUT, envio("100", "Autorizado o uso da NF-e", NPROT)),
    ]);
    let e = emitir(&c.ctx(), pedido65(), true, Modo::OfflineSeNecessario)
        .await
        .unwrap();
    assert_eq!(enviada(&e).situacao, Some(Situacao::Autorizada));
}

#[tokio::test]
async fn cancelar_avisa_do_prazo_nacional_antes_de_enviar_sem_bloquear() {
    let c = C65::novo(
        "nfce-cancela",
        "",
        vec![(AUT, envio("100", "Autorizado o uso da NF-e", NPROT))],
    );
    let e = emitir(&c.ctx(), pedido65(), true, Modo::Normal)
        .await
        .unwrap();
    let chave = e.chave().to_string();
    // autorizada as 09:00:05 de 03/10: dentro das 24 horas nao ha aviso
    assert!(aviso_de_prazo(&c.notas, &chave, agora() + Duration::hours(1)).is_none());
    // depois, o aviso diz o prazo nacional, a fonte e que a UF pode ter outro
    let aviso = aviso_de_prazo(&c.notas, &chave, agora() + Duration::hours(30)).unwrap();
    assert!(
        aviso.contains("04/10/2026 09:00") && aviso.contains("2P12-14"),
        "{aviso}"
    );
    assert!(aviso.contains("legislacao estadual"));
    // o aviso nao impede: o cancelamento sai e a SEFAZ decide
    c.roteiro(vec![(
        EVT,
        evento(
            "135",
            "Evento registrado e vinculado a NF-e",
            "135260000000099",
        ),
    )]);
    let r = nfe::cancelar(&c.ctx(), &chave, "Cupom emitido em duplicidade", None)
        .await
        .unwrap();
    assert!(r.erro().is_none());
    assert_eq!(
        c.notas.registro(&chave).unwrap().situacao,
        Situacao::Cancelada
    );
    // nota que nao esta na pasta: sem data de autorizacao nao ha o que dizer
    assert!(aviso_de_prazo(&c.notas, &"0".repeat(44), agora()).is_none());
}

#[tokio::test]
async fn fechar_o_caixa_avisa_com_a_acao_e_o_prazo_e_sai_com_codigo_diferente_de_zero() {
    let c = C65::novo("nfce-caixa", "", vec![]);
    // sem pendente: nada a avisar
    let vazia = listar_pendentes(&c.notas, agora()).unwrap();
    assert!(aviso_de_fechamento(&vazia).is_none() && erro_de_fechamento(&vazia).is_none());

    let e = emitir(&c.ctx(), pedido65(), true, Modo::Offline)
        .await
        .unwrap();
    let lista = listar_pendentes(&c.notas, agora()).unwrap();
    assert!(matches!(lista[0].prazo, Prazo::Folga(_)) && !lista[0].destaque());
    let aviso = aviso_de_fechamento(&lista).unwrap();
    assert!(
        aviso.contains("rustnf nfce pendentes --retomar")
            && aviso.contains("antes de 05/10/2026 23:59"),
        "{aviso}"
    );
    assert_eq!(erro_de_fechamento(&lista).unwrap().codigo_saida(), 4);
    assert_eq!(lista[0].para_json()["prazo"], "no_prazo");

    // menos de 1 hora para o prazo: destaque; depois do prazo: vencido, com destaque
    let fim = c.notas.registro(e.chave()).unwrap().prazo.unwrap();
    let quase = chrono::DateTime::from_timestamp(fim - 1800, 0).unwrap();
    let p = &listar_pendentes(&c.notas, quase).unwrap()[0];
    assert!(matches!(p.prazo, Prazo::AVencer(_)) && p.destaque());
    assert!(p.frase().contains("AGORA"));
    let tarde = chrono::DateTime::from_timestamp(fim + 7200, 0).unwrap();
    let lista = listar_pendentes(&c.notas, tarde).unwrap();
    assert!(matches!(lista[0].prazo, Prazo::Vencido(_)) && lista[0].destaque());
    assert!(
        lista[0].frase().contains("VENCEU")
            && lista[0].para_json()["segundos"].as_i64().unwrap() < 0
    );
    assert!(aviso_de_fechamento(&lista).unwrap().contains("JA VENCEU"));
}

#[test]
fn csc_guardar_testar_apagar_pelo_cofre_em_memoria() {
    let c = C65::novo(
        "nfce-csc",
        "[nfce]\nqr_versao = 2\nid_csc = \"1\"\n",
        vec![],
    );
    assert!(!crate::nfce::csc::existe(&c.cofre, &c.config).unwrap());
    crate::nfce::csc::guardar(&c.cofre, &c.config, &Segredo::novo(CSC_TESTE.into())).unwrap();
    assert!(crate::nfce::csc::existe(&c.cofre, &c.config).unwrap());
    let chave = crate::nfce::csc::chave_do_csc(&c.config).unwrap();
    assert!(!chave.contains(CSC_TESTE) && chave.contains("homologacao") && chave.ends_with(":1"));
    assert_eq!(c.cofre.ler(&chave).unwrap().unwrap().expor(), CSC_TESTE);
    crate::nfce::csc::apagar(&c.cofre, &c.config).unwrap();
    assert!(!crate::nfce::csc::existe(&c.cofre, &c.config).unwrap());
}

/// Uma off-line emitida e recusada na transmissao (225): devolve a chave dela.
async fn offline_recusada(c: &C65) -> String {
    let e = emitir(&c.ctx(), pedido65(), true, Modo::Offline)
        .await
        .unwrap();
    c.roteiro(vec![
        (
            CON,
            consulta(
                "217",
                "Rejeicao: NF-e nao consta na base de dados da SEFAZ",
                "",
            ),
        ),
        (
            AUT,
            envio("225", "Rejeicao: Falha no Schema XML do lote de NFe", ""),
        ),
    ]);
    nfe::retomar(&c.depois(5)).await.unwrap();
    assert!(!c.notas.registro(e.chave()).unwrap().recusa.is_empty());
    e.chave().to_string()
}

/// 539: o numero e' de outra nota na SEFAZ. A off-line sai da lista e gasta o numero, mas o XML do cupom entregue fica.
#[tokio::test]
async fn offline_com_o_numero_ja_usado_guarda_o_xml_do_cupom() {
    let c = C65::novo("nfce-offline-539", "", vec![]);
    let e = emitir(&c.ctx(), pedido65(), true, Modo::Offline)
        .await
        .unwrap();
    let xml = c.notas.ler_xml(e.chave()).unwrap();
    c.roteiro(vec![
        (
            CON,
            consulta("217", "NF-e nao consta na base de dados da SEFAZ", ""),
        ),
        (
            AUT,
            envio(
                "539",
                "Duplicidade de NF-e com diferenca na Chave de Acesso",
                "",
            ),
        ),
    ]);
    let feitos = nfe::retomar(&c.depois(5)).await.unwrap();
    assert_eq!(
        (feitos[0].status, feitos[0].situacao),
        ("numero_ja_usado", None)
    );
    let aviso = feitos[0].aviso_inteiro().unwrap();
    assert!(
        aviso.contains(&format!("recusadas/{}", e.chave())),
        "{aviso}"
    );
    assert!(c.notas.listar().unwrap().is_empty());
    let copia = c.notas.pasta().join("recusadas");
    let copia = copia.join(format!("{}-NFe.xml", e.chave()));
    assert_eq!(std::fs::read_to_string(copia).unwrap(), xml);
    // refazer o indice nao a traz de volta
    c.notas.reindexar().unwrap();
    assert!(c.notas.listar().unwrap().is_empty());
}

/// A copia do cupom e' a dos bytes da pasta, legiveis ou nao; o arquivo que nao se abre segura a nota.
#[tokio::test]
async fn a_correcao_guarda_o_cupom_como_ele_esta() {
    let c = C65::novo("nfce-cupom-bytes", "", vec![]);
    let chave = offline_recusada(&c).await;
    let r = c.notas.registro(&chave).unwrap();
    let nome = format!("{chave}-NFe.xml");
    let arquivo = (walk(c.notas.pasta()).into_iter())
        .find(|p| p.ends_with(&nome))
        .unwrap();
    std::fs::write(&arquivo, b"<NFe>\xff</NFe>").unwrap();
    c.notas.guardar_cupom_da_pasta(&r).unwrap();
    let copia = c.notas.pasta().join("recusadas").join(&nome);
    assert_eq!(std::fs::read(&copia).unwrap(), b"<NFe>\xff</NFe>");
    std::fs::remove_file(&copia).unwrap();
    // uma pasta no lugar do arquivo: existe, e nao se le
    std::fs::remove_file(&arquivo).unwrap();
    std::fs::create_dir(&arquivo).unwrap();
    assert!(c.notas.guardar_cupom_da_pasta(&r).is_err());
    std::fs::remove_dir(&arquivo).unwrap();
    c.notas.guardar_cupom_da_pasta(&r).unwrap();
    assert!(!c.notas.cupom_guardado(&chave).unwrap());
}

/// Os arquivos da pasta, com as subpastas.
fn walk(pasta: &std::path::Path) -> Vec<std::path::PathBuf> {
    let mut v = Vec::new();
    for e in std::fs::read_dir(pasta).unwrap() {
        let p = e.unwrap().path();
        if p.is_dir() {
            v.extend(walk(&p));
        } else {
            v.push(p);
        }
    }
    v
}

/// Corrigida e recusada com 539: a frase diz onde ficou o cupom, e a copia e' a que o consumidor levou, nao a corrigida.
#[tokio::test]
async fn a_correcao_com_o_numero_ja_usado_guarda_o_cupom_entregue() {
    let c = C65::novo("nfce-corrige-539", "", vec![]);
    let chave = offline_recusada(&c).await;
    let entregue = c.notas.ler_assinada(&chave).unwrap().unwrap();
    c.roteiro(vec![(
        AUT,
        envio("539", "Duplicidade de NF-e com diferenca na Chave", ""),
    )]);
    let e = emitir(&c.depois(900), correcao_do_1(), true, Modo::Normal)
        .await
        .unwrap();
    let frase = enviada(&e).frase();
    assert!(frase.contains(&format!("recusadas/{chave}")), "{frase}");
    assert!(c.notas.listar().unwrap().is_empty());
    let copia = c.notas.pasta().join("recusadas");
    let copia = std::fs::read_to_string(copia.join(format!("{chave}-NFe.xml"))).unwrap();
    assert_eq!(copia, entregue);
    assert!(!copia.contains("PEDIDO CORRIGIDO"));
}

fn correcao_do_1() -> Value {
    let mut p = pedido65();
    p["numero"] = json!(1);
    // a data nao vem no pedido: e' a da nota recusada que vale
    p.as_object_mut().unwrap().remove("emissao");
    p["inf_cpl"] = json!("PEDIDO CORRIGIDO");
    p
}

#[tokio::test]
async fn offline_recusada_se_corrige_com_a_mesma_chave_e_transmite() {
    let c = C65::novo("nfce-corrige", "", vec![]);
    let chave = offline_recusada(&c).await;
    let antes = c.notas.ler_assinada(&chave).unwrap().unwrap();
    // corrigida um dia depois: a data continua a da venda
    let depois = c.depois(86_400);
    let e = emitir(&depois, correcao_do_1(), true, Modo::Offline)
        .await
        .unwrap();
    assert_eq!(e.chave(), chave);
    let r = c.notas.registro(&chave).unwrap();
    assert_eq!((r.situacao, r.recusa.as_str()), (Situacao::Pendente, ""));
    assert!(r.offline && r.prazo.is_some());
    let nova = c.notas.ler_assinada(&chave).unwrap().unwrap();
    assert!(nova.contains("PEDIDO CORRIGIDO") && !antes.contains("PEDIDO CORRIGIDO"));
    for tag in ["dhEmi", "dhCont", "xJust", "cNF", "nNF", "tpEmis"] {
        let valor = |x: &str| {
            let i = x.find(&format!("<{tag}>")).unwrap();
            x[i..i + x[i..].find("</").unwrap()].to_string()
        };
        assert_eq!(valor(&nova), valor(&antes), "{tag}");
    }
    assert_eq!(c.notas.listar().unwrap().len(), 1, "nao nasceu outra nota");
    c.roteiro(vec![
        (
            CON,
            consulta(
                "217",
                "Rejeicao: NF-e nao consta na base de dados da SEFAZ",
                "",
            ),
        ),
        (AUT, envio("150", "Autorizado fora de prazo", NPROT)),
    ]);
    let feitos = nfe::retomar(&c.depois(86_410)).await.unwrap();
    assert_eq!(feitos[0].situacao, Some(Situacao::Autorizada));
}

#[tokio::test]
async fn a_correcao_no_modo_normal_transmite_na_hora_e_outra_recusa_nao_solta_o_numero() {
    let c = C65::novo("nfce-corrige-ja", "", vec![]);
    let chave = offline_recusada(&c).await;
    c.roteiro(vec![(AUT, envio("611", "Rejeicao: GTIN invalido", ""))]);
    let e = emitir(&c.depois(60), correcao_do_1(), true, Modo::Normal)
        .await
        .unwrap();
    let x = enviada(&e);
    assert_eq!(
        (x.chave.as_str(), x.situacao),
        (chave.as_str(), Some(Situacao::Pendente))
    );
    assert!(x.frase().contains("numero 1"), "{}", x.frase());
    assert!(c.notas.registro(&chave).unwrap().recusa.contains("611"));
    // o numero inutilizado nao serve mais, e o cupom entregue nao troca de numero: corrigir de novo nao adianta
    c.roteiro(vec![(AUT, envio("206", "Rejeicao: NF-e inutilizada", ""))]);
    let e = emitir(&c.depois(75), correcao_do_1(), true, Modo::Normal)
        .await
        .unwrap();
    let pendentes = listar_pendentes(&c.notas, agora()).unwrap();
    for frase in [enviada(&e).frase(), pendentes[0].frase()] {
        assert!(
            frase.contains("contador") && !frase.contains("de novo"),
            "{frase}"
        );
    }
    c.roteiro(vec![(AUT, envio("100", "Autorizado o uso da NF-e", NPROT))]);
    let e = emitir(&c.depois(90), correcao_do_1(), true, Modo::Normal)
        .await
        .unwrap();
    assert_eq!(enviada(&e).situacao, Some(Situacao::Autorizada));
    assert_eq!(e.chave(), chave);
    // autorizada, o numero e' de uma nota comum: nao se corrige mais
    let erro = emitir(&c.depois(120), correcao_do_1(), true, Modo::Normal)
        .await
        .unwrap_err();
    assert!(erro.to_string().contains("ja foi gasto"), "{erro}");
}

#[tokio::test]
async fn a_correcao_nao_muda_valor_consumidor_nem_data_e_a_nota_de_antes_fica() {
    let c = C65::novo("nfce-corrige-nao", "", vec![]);
    let chave = offline_recusada(&c).await;
    let antes = c.notas.ler_assinada(&chave).unwrap().unwrap();
    let linha = c.notas.registro(&chave).unwrap();
    let mut valor = correcao_do_1();
    valor["pagamentos"][0]["valor"] = json!("1998.00");
    valor["itens"][0]["valor_unitario"] = json!("999.00");
    let mut consumidor = correcao_do_1();
    consumidor["dest"] = json!({"documento": "52998224725", "ind_ie_dest": 9});
    let mut data = correcao_do_1();
    data["emissao"] = json!("2026-10-04T09:00:00-03:00");
    // o mesmo total com outra quantidade
    let mut quantidade = correcao_do_1();
    quantidade["itens"][0]["quantidade"] = json!("4");
    quantidade["itens"][0]["valor_unitario"] = json!("7.95");
    for (p, campo) in [
        (valor, "itens"),
        (quantidade, "itens"),
        (consumidor, "dest"),
        (data, "dhEmi"),
    ] {
        let erro = emitir(&c.depois(60), p, false, Modo::Offline)
            .await
            .unwrap_err();
        assert!(
            matches!(&erro, crate::erro::Erro::Recusa { campo: x, .. } if x.starts_with(campo)),
            "{campo}: {erro:?}"
        );
        assert_eq!(c.notas.ler_assinada(&chave).unwrap().unwrap(), antes);
        assert_eq!(c.notas.registro(&chave).unwrap(), linha);
    }
}

#[tokio::test]
async fn off_line_ainda_nao_recusada_nao_se_troca_pelo_numero() {
    let c = C65::novo("nfce-corrige-cedo", "", vec![]);
    emitir(&c.ctx(), pedido65(), true, Modo::Offline)
        .await
        .unwrap();
    let erro = emitir(&c.depois(5), correcao_do_1(), true, Modo::Offline)
        .await
        .unwrap_err();
    assert!(erro.to_string().contains("pendente"), "{erro}");
}

/// A correcao troca o XML com a mesma chave: enquanto ela (ou a retomada) envia, ninguem mais manda essa chave.
#[tokio::test]
async fn a_correcao_e_a_retomada_nao_enviam_ao_mesmo_tempo() {
    let c = C65::novo("nfce-corrige-vez", "", vec![]);
    let chave = offline_recusada(&c).await;
    let antes = c.notas.ler_assinada(&chave).unwrap().unwrap();
    let vez = c.notas.vez_de_enviar().unwrap();
    let erro = emitir(&c.depois(60), correcao_do_1(), true, Modo::Normal)
        .await
        .unwrap_err();
    assert!(
        matches!(&erro, crate::erro::Erro::Conflito(m) if m.contains("corrigidas agora")),
        "{erro:?}"
    );
    assert!(nfe::retomar(&c.depois(60)).await.is_err());
    assert_eq!(c.notas.ler_assinada(&chave).unwrap().unwrap(), antes);
    drop(vez);
    c.roteiro(vec![(AUT, envio("100", "Autorizado o uso da NF-e", NPROT))]);
    emitir(&c.depois(60), correcao_do_1(), true, Modo::Normal)
        .await
        .unwrap();
    // solta no fim do envio
    c.notas.vez_de_enviar().unwrap();
}

#[tokio::test]
async fn a_correcao_pedida_nao_vira_venda_nova_no_outro_ambiente_nem_depois_de_resolvida() {
    let mut c = C65::novo("nfce-corrige-exige", "", vec![]);
    let chave = offline_recusada(&c).await;
    c.config.nfe.ambiente = "producao".into();
    c.config.nfce.ambiente = "producao".into();
    let erro = corrigir(&c.depois(60), correcao_do_1(), true, Modo::Normal, &chave)
        .await
        .unwrap_err();
    assert!(
        erro.to_string().contains("volte ao ambiente dela"),
        "{erro}"
    );
    assert_eq!(c.notas.listar().unwrap().len(), 1);
    assert!(c.notas.registro(&chave).unwrap().corrigivel());

    c.config.nfe.ambiente = "homologacao".into();
    c.config.nfce.ambiente = "homologacao".into();
    c.roteiro(vec![(AUT, envio("100", "Autorizado o uso da NF-e", NPROT))]);
    corrigir(&c.depois(60), correcao_do_1(), true, Modo::Normal, &chave)
        .await
        .unwrap();
    let erro = corrigir(&c.depois(90), correcao_do_1(), true, Modo::Normal, &chave)
        .await
        .unwrap_err();
    assert!(
        erro.to_string().contains("nao espera mais correcao"),
        "{erro}"
    );
    assert_eq!(c.notas.listar().unwrap().len(), 1);
}

#[tokio::test]
async fn a_frase_da_nfce_nao_mexe_no_texto_da_sefaz_e_separa_as_frases() {
    let motivo = "Rejeicao: NFC-e ou NF-e com DANFE Simplificado com Data-Hora de emissao atrasada";
    let c = C65::novo("nfce-frase", "", vec![(AUT, envio("704", motivo, ""))]);
    let Emissao::Enviada(e) = emitir(&c.ctx(), pedido(), false, Modo::Normal)
        .await
        .unwrap()
    else {
        panic!("saiu off-line")
    };
    assert_eq!(
        e.frase(),
        format!(
            "Rejeitada (704): {motivo}. O numero 1 da serie 1 continua livre: corrija o pedido e emita de novo."
        )
    );
}

#[tokio::test]
async fn a_nfce_sem_resposta_diz_nfce_na_frase_e_no_erro() {
    let c = C65::novo(
        "nfce-frase-pendente",
        "",
        vec![(AUT, tempo()), (CON, tempo())],
    );
    let r = emitir(&c.ctx(), pedido(), false, Modo::Normal)
        .await
        .unwrap();
    let erro = r.erro().unwrap().to_string();
    for texto in [r.para_json()["frase"].as_str().unwrap(), erro.as_str()] {
        assert!(texto.contains("A NFC-e ficou PENDENTE"), "{texto}");
        assert!(!texto.contains("NF-e"), "{texto}");
    }
}

#[test]
fn os_cupons_off_line_emitidos_juntos_levam_numeros_seguidos() {
    let c = C65::novo("nfce-juntos", "", vec![]);
    let largada = std::sync::Barrier::new(6);
    let mut numeros: Vec<u64> = std::thread::scope(|s| {
        let fios: Vec<_> = (0..6)
            .map(|_| {
                s.spawn(|| {
                    let notas = NotasNfe::abrir_nfce(c.pasta.caminho().join("notas")).unwrap();
                    let ctx = Contexto::novo(&c.cliente, &c.certificado, &c.config, Some(&notas))
                        .com_agora(agora())
                        .com_qr(opcoes_qr(&c.cofre, &c.config).unwrap());
                    let rt = tokio::runtime::Builder::new_current_thread()
                        .build()
                        .unwrap();
                    largada.wait();
                    match rt.block_on(emitir(&ctx, pedido(), false, Modo::Offline)) {
                        Ok(Emissao::Offline(g)) => g.numero,
                        outro => panic!("{outro:?}"),
                    }
                })
            })
            .collect();
        fios.into_iter().map(|f| f.join().unwrap()).collect()
    });
    numeros.sort_unstable();
    assert_eq!(numeros, [1, 2, 3, 4, 5, 6]);
}

/// Na contingencia off-line o cupom vai para o consumidor antes de a SEFAZ ver a nota: o certificado de outra empresa, que ela
/// recusa (213), se descobre antes.
#[tokio::test]
async fn o_cupom_off_line_nao_sai_com_o_certificado_de_outra_empresa() {
    let mut c = C65::novo("nfce-outra-empresa", "", vec![]);
    let pfx = rustnf::assinatura::cert_a1::gerar_teste(
        "12ABC34501DE35",
        "OUTRA EMPRESA",
        "t",
        900,
        true,
        false,
        agora() - Duration::days(10),
    )
    .unwrap();
    c.certificado = rustnf::assinatura::cert_a1::carregar(&pfx, "t").unwrap();
    let e = emitir(&c.ctx(), pedido65(), true, Modo::Offline)
        .await
        .unwrap_err();
    assert!(e.to_string().contains("outra empresa"), "{e}");
    assert!(c.notas.listar().unwrap().is_empty(), "nada ficou na pasta");
}
