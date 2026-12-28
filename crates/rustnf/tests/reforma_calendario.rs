// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Inicio da cobranca da CBS e do IBS (`reforma::calendario`): com o inicio da lei (1o/1/2027) o ano de regime e' o
//! civil; com o 1o/3/2027 do acordo nas ADIs 8.053 e 8.071 (o padrao), janeiro e fevereiro de 2027 seguem as regras de 2026
//! em todo o motor (PIS/COFINS exigidos, IBS/CBS fora do `vNFTot`, sem o redutor de 2027), menos no numero do destaque,
//! que ja' e' o de 2027 (Comunicado Conjunto RFB/CGIBS de 23/12/2026). O inicio vale para o processo inteiro: os testes
//! daqui se revezam por uma trava e devolvem o padrao no fim. Pedidos com documentos e nomes ficticios.

use std::sync::{Mutex, MutexGuard};

use chrono::NaiveDate;
use rustnf::nfe::montagem::{montar, nota_de_json, AVISO_VALOR_COMERCIAL};
use rustnf::reforma::aliquotas::{
    aliquotas, aliquotas_com, publicadas_de_json, redutor_compra_gov, Publicadas,
};
use rustnf::reforma::calendario::{
    ano_da_reforma, ano_da_reforma_no_mes, com_inicio_fixo, conferir_inicio,
    definir_inicio_cobranca, inicio_cobranca, ler_inicio, testes_estendidos_em,
    INICIO_COBRANCA_LEI, INICIO_COBRANCA_PADRAO, INICIO_COBRANCA_PROPOSTO,
};
use serde_json::{json, Value};

static TRAVA: Mutex<()> = Mutex::new(());

/// Segura a trava com o inicio dado e volta ao padrao ao sair.
struct Inicio(#[allow(dead_code)] MutexGuard<'static, ()>);

impl Inicio {
    fn com(d: Option<NaiveDate>) -> Self {
        let g = TRAVA
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        definir_inicio_cobranca(d).unwrap();
        Inicio(g)
    }
}

impl Drop for Inicio {
    fn drop(&mut self) {
        definir_inicio_cobranca(None).unwrap();
    }
}

/// Venda de regime normal com IBS/CBS calculado pela data (aliquotas da lei), emitida no dia dado.
fn venda(dia: &str) -> Value {
    let p = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/casos/nfe_montar_avisos.json");
    let c: Value = serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap();
    let mut v = c["casos"]
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["nome"] == "cumulativo_com_as_aliquotas_do_nao_cumulativo")
        .unwrap()["entrada"]
        .clone();
    v["emissao"] = json!(format!("{dia}T10:00:00-03:00"));
    v["itens"][0]["ibscbs"] =
        json!({"cst": "000", "cclass_trib": "000001", "vbc": "100.00", "data": dia});
    v
}

fn sem_pis_cofins(mut v: Value) -> Value {
    let i = v["itens"][0].as_object_mut().unwrap();
    i.remove("pis");
    i.remove("cofins");
    v
}

fn aliq(dia: &str) -> (i64, i64, i64) {
    let a = aliquotas(dia, None, false).unwrap();
    (a.ibs_uf, a.ibs_mun, a.cbs)
}

#[test]
fn o_padrao_e_o_primeiro_de_marco_do_acordo_homologado() {
    let _g = Inicio::com(None);
    assert_eq!(INICIO_COBRANCA_PADRAO, INICIO_COBRANCA_PROPOSTO);
    assert_eq!(inicio_cobranca().to_string(), "2027-03-01");
    // sem ninguem definir nada: as de teste ate' 31/12/2026 e as reais desde 01/01/2027, dois meses antes da cobranca
    assert_eq!(aliq("2026-12-31"), (1_000, 0, 9_000));
    assert_eq!(aliq("2027-01-01"), (500, 500, 104_000));
    assert_eq!(aliq("2027-02-28"), (500, 500, 104_000));
    assert_eq!(aliq("2027-03-01"), (500, 500, 104_000));
}

#[test]
fn com_o_inicio_da_lei_o_ano_de_regime_e_o_civil_e_so_aceita_dia_1o_de_2027() {
    let _g = Inicio::com(Some(INICIO_COBRANCA_LEI));
    assert_eq!(inicio_cobranca(), INICIO_COBRANCA_LEI);
    assert_eq!(INICIO_COBRANCA_LEI.to_string(), "2027-01-01");
    assert_eq!(INICIO_COBRANCA_PROPOSTO.to_string(), "2027-03-01");
    for ruim in ["2027-03-02", "2028-01-01", "2026-12-01"] {
        let d: NaiveDate = ruim.parse().unwrap();
        assert!(definir_inicio_cobranca(Some(d)).is_err(), "{ruim}");
        assert_eq!(inicio_cobranca(), INICIO_COBRANCA_LEI, "{ruim}");
    }
    // pelo inicio da lei, o ano de regime e' o ano civil
    for (dia, ano) in [
        ("2026-12-31", 2026),
        ("2027-01-01", 2027),
        ("2027-02-28", 2027),
    ] {
        assert_eq!(ano_da_reforma(dia).unwrap(), ano, "{dia}");
    }
    assert_eq!(ano_da_reforma_no_mes(2027, 1), 2027);
    assert!(!testes_estendidos_em("2027-01-01".parse().unwrap()));
}

#[test]
fn com_o_inicio_em_marco_janeiro_e_fevereiro_seguem_no_periodo_de_testes() {
    let _g = Inicio::com(Some(INICIO_COBRANCA_PROPOSTO));
    for (dia, ano) in [
        ("2026-12-31", 2026),
        ("2027-01-01", 2026),
        ("2027-02-28", 2026),
        ("2027-02", 2026),
        ("2027", 2026),
        ("2027-03-01", 2027),
        ("2028-01-01", 2028),
    ] {
        assert_eq!(ano_da_reforma(dia).unwrap(), ano, "{dia}");
    }
    assert_eq!(ano_da_reforma_no_mes(2027, 2), 2026);
    assert_eq!(ano_da_reforma_no_mes(2027, 3), 2027);
    // so' os dias de 2027 antes do inicio sao o periodo de testes ESTENDIDO; 2026 e' o periodo de testes da lei
    for (dia, estendido) in [
        ("2026-12-31", false),
        ("2027-01-01", true),
        ("2027-02-28", true),
        ("2027-03-01", false),
    ] {
        assert_eq!(
            testes_estendidos_em(dia.parse().unwrap()),
            estendido,
            "{dia}"
        );
    }
    // o numero do destaque ja' e' o de 2027 (0,05% + 0,05%, CBS 10,4%); o regime da conta segue o de 2026
    assert_eq!(aliq("2027-02-28"), (500, 500, 104_000));
    assert_eq!(aliq("2027-03-01"), (500, 500, 104_000));
    let a = aliquotas("2027-02-28", None, false).unwrap();
    assert_eq!(a.ano, 2026);
    assert!(
        a.fonte.contains("Comunicado Conjunto RFB/CGIBS")
            && a.fonte.contains("periodo de testes estendido")
            && a.fonte.contains("2027-03-01"),
        "{}",
        a.fonte
    );
    // o optante do Simples segue fora, como em 2026
    assert!(!aliquotas("2027-02-28", None, true).unwrap().aplica);
    // o redutor da compra governamental de 2027 so' com a cobranca
    assert_eq!(redutor_compra_gov("2027-02-28").unwrap(), None);
    assert_eq!(
        redutor_compra_gov("2027-03-01").unwrap().map(|r| r.0),
        Some("39.7")
    );
}

/// A tabela informada vale tambem antes da cobranca. Se ela nao traz a CBS da data, o destaque leva a publicada que a
/// biblioteca embarca, com aviso: nunca a de 2026, calada.
#[test]
fn a_tabela_informada_vale_em_janeiro_e_sem_a_cbs_fica_a_embarcada_com_aviso() {
    let _g = Inicio::com(None);
    let em_janeiro = |p: Value| aliquotas("2027-01-15", Some(&publicadas_de_json(&p)), false);
    let a = em_janeiro(json!({"2027": {"cbs_referencia": "8.8"}})).unwrap();
    assert_eq!((a.ano, a.cbs, a.ibs_uf), (2026, 87_000, 500));
    assert!(a.avisos.concat().contains("difere"), "{:?}", a.avisos);
    for sem_cbs in [
        json!({"2027": {"ibs_uf": "0.05"}}),
        json!({"2027": {"trocas": [{"inicio": "2027-03-01", "cbs": "10.4"}]}}),
    ] {
        let a = em_janeiro(sem_cbs.clone()).unwrap();
        assert_eq!(
            (a.confirmado, a.cbs, a.ibs_mun),
            (true, 104_000, 500),
            "{sem_cbs}"
        );
        assert!(
            a.avisos.concat().contains("nao traz a CBS"),
            "{:?}",
            a.avisos
        );
    }
    // o IBS de 2027 e' fixado em lei tambem no destaque de janeiro
    for errada in [
        json!({"2027": {"cbs": "10.4", "ibs_uf": "0.1"}}),
        json!({"2027": {"ibs_uf": "0.1"}}),
    ] {
        let e = em_janeiro(errada).unwrap_err();
        assert_eq!(e.regra, "fixado_em_lei");
    }
}

#[test]
fn o_destaque_real_vale_pelo_ano_civil_mesmo_com_a_cobranca_em_junho() {
    let _g = Inicio::com("2027-06-01".parse().ok());
    let a = aliquotas("2027-04-10", None, false).unwrap();
    assert_eq!((a.ano, a.cbs, a.ibs_uf), (2026, 104_000, 500));
    assert!(a.fonte.contains("comeca em 2027-06-01"), "{}", a.fonte);
    // sem nenhuma CBS de 2027, fica a de 2026
    let a = aliquotas_com("2027-01-15", None, &Publicadas::new(), false).unwrap();
    assert_eq!((a.confirmado, a.cbs, a.ibs_uf), (true, 9_000, 1_000));
}

#[test]
fn pelo_inicio_da_lei_janeiro_de_2027_ja_e_cobranca() {
    let _g = Inicio::com(Some(INICIO_COBRANCA_LEI));
    assert_eq!(aliq("2027-02-28"), (500, 500, 104_000));
    assert_eq!(
        redutor_compra_gov("2027-01-01").unwrap().map(|r| r.0),
        Some("39.7")
    );
}

#[test]
fn a_nfe_de_fevereiro_sai_como_em_2026_e_a_de_marco_como_em_2027() {
    let _g = Inicio::com(Some(INICIO_COBRANCA_PROPOSTO));
    // fevereiro: CBS de 2027 no destaque, IBS/CBS fora do total (vNFTot = vNF), sem o aviso do DANFE, PIS/COFINS exigidos
    let m = montar(&nota_de_json(&venda("2027-02-26")).unwrap()).unwrap();
    assert!(m.xml.contains("<pCBS>10.4000</pCBS>"), "{}", m.xml);
    assert!(m.xml.contains("<vCBS>10.40</vCBS>"), "{}", m.xml);
    assert_eq!(m.totais.get("vNFTot"), m.totais.get("vNF"));
    assert!(!m.xml.contains(AVISO_VALOR_COMERCIAL));
    let e = montar(&nota_de_json(&sem_pis_cofins(venda("2027-02-26"))).unwrap()).unwrap_err();
    assert_eq!(e.campo, "PIS", "{e}");
    // marco: CBS de 2027 e o total com os tributos; PIS/COFINS dispensados
    let m = montar(&nota_de_json(&venda("2027-03-01")).unwrap()).unwrap();
    assert!(m.xml.contains("<pCBS>10.4000</pCBS>"), "{}", m.xml);
    assert_ne!(m.totais.get("vNFTot"), m.totais.get("vNF"));
    assert!(m.xml.contains(AVISO_VALOR_COMERCIAL));
    assert!(montar(&nota_de_json(&sem_pis_cofins(venda("2027-03-01"))).unwrap()).is_ok());
}

#[test]
fn pelo_inicio_da_lei_a_nfe_de_fevereiro_ja_sai_como_em_2027() {
    let _g = Inicio::com(Some(INICIO_COBRANCA_LEI));
    let m = montar(&nota_de_json(&venda("2027-02-26")).unwrap()).unwrap();
    assert!(m.xml.contains("<pCBS>10.4000</pCBS>"), "{}", m.xml);
    assert_ne!(m.totais.get("vNFTot"), m.totais.get("vNF"));
    assert!(montar(&nota_de_json(&sem_pis_cofins(venda("2027-02-26"))).unwrap()).is_ok());
}

/// Chave ficticia de NF-e (modelo 55) emitida em AAMM; o DV nao importa para o ano.
fn chave_nfe(aamm: &str) -> String {
    format!("35{aamm}11222333000181550010000000011000000010")
}

/// Devolucao de marco de 2027 com a CBS monofasica ad valorem, referenciando a NF-e do mes dado: so' passa se a
/// referenciada for emitida antes de 2027 (NT 2025.002 UB100-10, excecao 1).
fn devolucao_referenciando(
    aamm: &str,
) -> Result<rustnf::nfe::montagem::Nota, rustnf::nfe::montagem::ErroMontagem> {
    let mut v = sem_pis_cofins(venda("2027-03-10"));
    v["tp_amb"] = json!(1);
    v["fin_nfe"] = json!(4);
    v["refs_nfe"] = json!([chave_nfe(aamm)]);
    v["itens"][0]["ibscbs"] = json!({
        "cst": "620", "cclass_trib": "620001", "vbc": "0", "data": "2027-03-10",
        "mono": {"ibs": {"padrao": {"vbc": "100.00", "p_uf": "1", "p_mun": "0"}},
                 "cbs": {"padrao": {"vbc": "100.00", "p": "1"}}}
    });
    nota_de_json(&v)
}

#[test]
fn a_nota_referenciada_conta_pelo_ano_da_emissao_e_nao_pelo_inicio_da_cobranca() {
    // a NT 2025.002 v1.62 manteve "data de emissao anterior a 2027": janeiro e fevereiro de 2027 nao entram
    for inicio in [INICIO_COBRANCA_PROPOSTO, INICIO_COBRANCA_LEI] {
        let _g = Inicio::com(Some(inicio));
        assert!(devolucao_referenciando("2612").is_ok(), "{inicio}");
        for mes in ["2701", "2702", "2703"] {
            let e = devolucao_referenciando(mes).unwrap_err();
            assert!(e.to_string().contains("UB100-10"), "{inicio} {mes}: {e}");
        }
    }
}

/// O caso `pl010i_debito_07_d_perda` de `nfe_montar_dperda.json` (debito 07, perda em estoque com estorno), com a
/// data da perda dada: as rejeicoes do `conferir`.
fn perda_em(dp: &str) -> Vec<String> {
    let p = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/casos/nfe_montar_dperda.json");
    let c: Value = serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap();
    let mut v = c["casos"]
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["nome"] == "pl010i_debito_07_d_perda")
        .unwrap()["entrada"]
        .clone();
    v["itens"][0]["ibscbs"]["estorno"]["d_perda"] = json!(dp);
    rustnf::nfe::montagem::conferir(&nota_de_json(&v).unwrap())
}

#[test]
fn a_data_minima_da_perda_fica_a_do_texto_da_nt() {
    // a rejeicao 1320 (UB118a-30) tem 01/01/2027 no texto: o `conferir` nao recusa o que a SEFAZ aceita
    let r1320 = ["1320-Rejeicao: Data da perda menor que a data permitida [nItem: 1]"];
    for inicio in [Some(INICIO_COBRANCA_PROPOSTO), Some(INICIO_COBRANCA_LEI)] {
        let _g = Inicio::com(inicio);
        assert!(perda_em("2027-02-28").is_empty(), "{inicio:?}");
        assert!(perda_em("2027-01-01").is_empty(), "{inicio:?}");
        assert_eq!(perda_em("2026-12-31"), r1320, "{inicio:?}");
    }
}

#[test]
fn bem_de_capital_vendido_no_periodo_de_testes_estendido_nao_reduz_a_cbs() {
    use rustnf::reforma::calculo::red_bc_art406;
    let cbs = |venda: &str| {
        red_bc_art406("100.00", 2026, venda, "100.00")
            .unwrap()
            .and_then(|r| r.cbs)
    };
    {
        let _g = Inicio::com(Some(INICIO_COBRANCA_PROPOSTO));
        assert_eq!(cbs("2027-02-28"), None);
        assert_eq!(cbs("2027-03-01"), Some(10_000));
    }
    let _g = Inicio::com(Some(INICIO_COBRANCA_LEI));
    assert_eq!(cbs("2027-02-28"), Some(10_000));
}

#[test]
fn o_periodo_de_testes_estendido_aceita_as_aliquotas_dos_dois_anos_nos_dois_ambientes() {
    // NT 2025.002 v1.62 (UB18-10 e UB37-10 exc. 4, UB56-20 exc. 7), e so' elas
    let pedido = |tp_amb: i64, uf: &str, mun: &str, cbs: &str| {
        let mut v = venda("2027-02-15");
        v["tp_amb"] = json!(tp_amb);
        v["itens"][0]["ibscbs"] = json!({
            "cst": "000", "cclass_trib": "000001", "vbc": "100.00", "data": "2027-02-15",
            "aliquotas": {"ibs_uf": uf, "ibs_mun": mun, "cbs": cbs}
        });
        nota_de_json(&v)
    };
    let _g = Inicio::com(Some(INICIO_COBRANCA_PROPOSTO));
    for amb in [1, 2] {
        assert!(pedido(amb, "0.05", "0.05", "10.4").is_ok(), "{amb}");
        assert!(pedido(amb, "0.1", "0", "0.9").is_ok(), "{amb}");
        for (uf, mun, cbs, regra) in [
            ("0.2", "0.05", "10.4", "UB18-10"),
            ("0.05", "0.1", "10.4", "UB37-10"),
            ("0.05", "0.05", "10.5", "UB56-20"),
        ] {
            let e = pedido(amb, uf, mun, cbs).unwrap_err();
            assert!(e.to_string().contains(regra), "{amb} {regra}: {e}");
        }
    }
}

#[test]
fn o_aviso_de_pis_cofins_segue_ate_o_inicio_da_cobranca() {
    // o caso base e' o de PIS/COFINS cumulativo com as aliquotas do nao cumulativo: avisa enquanto o PIS/COFINS existe
    let avisos = |dia: &str| {
        montar(&nota_de_json(&venda(dia)).unwrap())
            .unwrap()
            .avisos
            .iter()
            .filter(|a| a.tipo == rustnf::nfe::montagem::TipoAviso::PisCofinsRegime)
            .count()
    };
    {
        let _g = Inicio::com(Some(INICIO_COBRANCA_PROPOSTO));
        assert!(avisos("2027-02-26") > 0);
        assert_eq!(avisos("2027-03-01"), 0);
    }
    let _g = Inicio::com(Some(INICIO_COBRANCA_LEI));
    assert_eq!(avisos("2027-02-26"), 0);
    assert!(avisos("2026-12-30") > 0);
}

/// A leitura do texto (a da configuracao do programa) e a conferencia nao mexem no inicio do processo.
#[test]
fn ler_e_conferir_o_inicio_sem_troca_lo() {
    let _g = Inicio::com(Some(INICIO_COBRANCA_LEI));
    for vazio in ["", "   "] {
        assert_eq!(ler_inicio(vazio).unwrap(), None, "{vazio:?}");
    }
    assert_eq!(
        ler_inicio(" 2027-03-01 ").unwrap(),
        Some(INICIO_COBRANCA_PROPOSTO)
    );
    assert_eq!(ler_inicio("2027-12-01").unwrap(), "2027-12-01".parse().ok());
    for ruim in [
        "2027-03-02",
        "2028-01-01",
        "2026-12-01",
        "2027-3-1",
        "2027-03-1",
        "01/03/2027",
        "2027/03/01",
        "2027-02-30",
        "2027-13-01",
        "2027-03-01T00:00:00",
        "+2027-03-01",
        "marco",
        "1",
    ] {
        let e = ler_inicio(ruim).unwrap_err();
        assert_eq!(e.regra, "inicio_cobranca", "{ruim}");
    }
    assert!(conferir_inicio(INICIO_COBRANCA_LEI).is_ok());
    assert!(conferir_inicio("2027-06-01".parse().unwrap()).is_ok());
    for ruim in ["2027-06-02", "2028-06-01", "2026-06-01"] {
        assert!(conferir_inicio(ruim.parse().unwrap()).is_err(), "{ruim}");
    }
    assert_eq!(inicio_cobranca(), INICIO_COBRANCA_LEI);
}

/// Revisao cega b709997 (2a opiniao): a troca do inicio vinda de outra thread no meio de uma operacao nao a muda; ao
/// sair, vale o novo. Aninhado, vale o de fora; `panic` dentro devolve a thread ao inicio do processo.
#[test]
fn o_inicio_fica_fixo_na_operacao_em_curso() {
    use std::sync::{Arc, Barrier};
    let _g = Inicio::com(Some(INICIO_COBRANCA_LEI));
    let entrou = Arc::new(Barrier::new(2));
    let trocou = Arc::new(Barrier::new(2));
    let (e, t) = (Arc::clone(&entrou), Arc::clone(&trocou));
    let operacao = std::thread::spawn(move || {
        com_inicio_fixo(|| {
            e.wait();
            t.wait();
            // a outra thread ja' trocou para marco: aqui segue o da lei
            let dentro = (inicio_cobranca(), ano_da_reforma("2027-02-10").unwrap());
            let aninhado = com_inicio_fixo(inicio_cobranca);
            (dentro, aninhado)
        })
    });
    entrou.wait();
    definir_inicio_cobranca(Some(INICIO_COBRANCA_PROPOSTO)).unwrap();
    trocou.wait();
    let (dentro, aninhado) = operacao.join().unwrap();
    assert_eq!(dentro, (INICIO_COBRANCA_LEI, 2027));
    assert_eq!(aninhado, INICIO_COBRANCA_LEI);
    // fora da operacao, o novo
    assert_eq!(inicio_cobranca(), INICIO_COBRANCA_PROPOSTO);
    assert_eq!(com_inicio_fixo(inicio_cobranca), INICIO_COBRANCA_PROPOSTO);
    // panic dentro: a thread volta a seguir o processo
    let r = std::panic::catch_unwind(|| com_inicio_fixo(|| panic!("de proposito")));
    assert!(r.is_err());
    definir_inicio_cobranca(Some(INICIO_COBRANCA_LEI)).unwrap();
    assert_eq!(inicio_cobranca(), INICIO_COBRANCA_LEI);
    // a montagem e a leitura do pedido nao deixam a thread presa ao inicio delas
    definir_inicio_cobranca(Some(INICIO_COBRANCA_PROPOSTO)).unwrap();
    let m = montar(&nota_de_json(&venda("2027-02-26")).unwrap()).unwrap();
    assert_eq!(m.totais.get("vNFTot"), m.totais.get("vNF"));
    definir_inicio_cobranca(Some(INICIO_COBRANCA_LEI)).unwrap();
    let m = montar(&nota_de_json(&venda("2027-02-26")).unwrap()).unwrap();
    assert_ne!(m.totais.get("vNFTot"), m.totais.get("vNF"));
}

/// Revisao cega 83c2fde (2a opiniao): a NF-e lida por um inicio sai inteira por ele, mesmo que o processo troque o
/// inicio antes da montagem (a emissao le o pedido e monta depois).
#[test]
fn a_nfe_lida_por_um_inicio_e_montada_por_ele() {
    let _g = Inicio::com(Some(INICIO_COBRANCA_LEI));
    let pela_lei = nota_de_json(&venda("2027-02-26")).unwrap();
    assert_eq!(pela_lei.inicio_cobranca, INICIO_COBRANCA_LEI);
    definir_inicio_cobranca(Some(INICIO_COBRANCA_PROPOSTO)).unwrap();
    let por_marco = nota_de_json(&venda("2027-02-26")).unwrap();
    assert_eq!(por_marco.inicio_cobranca, INICIO_COBRANCA_PROPOSTO);
    // lida pela lei, montada com o processo ja' em marco: segue a lei (CBS de 2027, total com os tributos)
    let m = montar(&pela_lei).unwrap();
    assert!(m.xml.contains("<pCBS>10.4000</pCBS>"), "{}", m.xml);
    assert_ne!(m.totais.get("vNFTot"), m.totais.get("vNF"));
    definir_inicio_cobranca(Some(INICIO_COBRANCA_LEI)).unwrap();
    // lida em marco, montada com o processo de volta a lei: segue marco (fora do total)
    let m = montar(&por_marco).unwrap();
    assert_eq!(m.totais.get("vNFTot"), m.totais.get("vNF"));
    // e a montagem nao deixa a thread presa ao inicio da nota
    assert_eq!(inicio_cobranca(), INICIO_COBRANCA_LEI);
}
