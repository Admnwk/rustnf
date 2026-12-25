// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Contrato do DANFE da NF-e: `tests/casos/danfe.json`. O `dados()` tem de bater com a foto guardada (conteudo e
//! plano das folhas; das operacoes de desenho guarda-se o SHA-256 de cada folha), com as conferencias feitas a mao, e
//! o PDF tem de sair com as folhas do plano e sempre com os mesmos bytes. As medidas do Anexo II (margens, codigo de
//! barras, corpos de fonte) sao conferidas nas operacoes de desenho.

use rustnf::danfe::{self, barras, ErroDanfe, Leiaute, Opcoes};
use serde_json::Value;
use sha2::{Digest, Sha256};

fn golden() -> Value {
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/casos/danfe.json");
    serde_json::from_str(&std::fs::read_to_string(p).expect("ler o contrato"))
        .expect("contrato e' JSON")
}

fn texto<'a>(v: &'a Value, campo: &str) -> &'a str {
    v[campo]
        .as_str()
        .unwrap_or_else(|| panic!("campo `{campo}` ausente"))
}

fn op<'a>(o: &'a Value, logo: Option<&'a [u8]>) -> Opcoes<'a> {
    Opcoes {
        canhoto: o.get("canhoto").and_then(Value::as_bool).unwrap_or(true),
        logo,
        protocolo_epec: o.get("protocolo_epec").and_then(Value::as_str),
        cancelada: o.get("cancelada").and_then(Value::as_bool).unwrap_or(false),
        leiaute: o
            .get("leiaute")
            .and_then(Value::as_str)
            .map_or(Leiaute::Auto, |s| s.parse().expect("leiaute")),
    }
}

fn caso<'a>(g: &'a Value, nome: &str) -> &'a Value {
    g["casos"]
        .as_array()
        .expect("casos")
        .iter()
        .find(|c| texto(c, "nome") == nome)
        .unwrap_or_else(|| panic!("caso `{nome}` ausente"))
}

fn gerar(c: &Value) -> Value {
    danfe::dados(texto(c, "xml").as_bytes(), &op(&c["opcoes"], None)).expect("dados")
}

fn sha(v: &Value) -> String {
    Sha256::digest(serde_json::to_string(v).expect("json").as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn operacoes(d: &Value, folha: usize) -> &[Value] {
    d["paginas"][folha]["ops"].as_array().expect("ops")
}

fn diferencas(a: &Value, b: &Value, caminho: &str, out: &mut Vec<String>) {
    match (a, b) {
        (Value::Object(x), Value::Object(y)) => {
            for k in x.keys().chain(y.keys().filter(|k| !x.contains_key(*k))) {
                diferencas(
                    x.get(k).unwrap_or(&Value::Null),
                    y.get(k).unwrap_or(&Value::Null),
                    &format!("{caminho}.{k}"),
                    out,
                );
            }
        }
        (Value::Array(x), Value::Array(y)) if x.len() == y.len() => {
            for (i, (p, q)) in x.iter().zip(y).enumerate() {
                diferencas(p, q, &format!("{caminho}[{i}]"), out);
            }
        }
        // o parser padrao do serde_json (sem `float_roundtrip`) pode ler o decimal guardado 1 ulp ao lado do que o
        // `to_string` escreveu (191.89999999999998 volta 191.9): medida compara com tolerancia relativa
        (Value::Number(x), Value::Number(y))
            if x.as_f64()
                .zip(y.as_f64())
                .is_some_and(|(p, q)| (p - q).abs() <= 1e-12 * p.abs().max(q.abs()).max(1.0)) => {}
        _ if a != b => out.push(format!("{caminho}: obtido {a} != guardado {b}")),
        _ => {}
    }
}

#[test]
fn foto_guardada_campo_a_campo() {
    let g = golden();
    for c in g["casos"].as_array().expect("casos") {
        let nome = texto(c, "nome");
        let mut d = gerar(c);
        let paginas = d["paginas"].take();
        let mut dif = Vec::new();
        diferencas(&d, &c["dados"], nome, &mut dif);
        assert!(
            dif.is_empty(),
            "{} diferencas, as primeiras:\n{}",
            dif.len(),
            dif[..dif.len().min(15)].join("\n")
        );
        let shas: Vec<String> = paginas
            .as_array()
            .expect("paginas")
            .iter()
            .map(|p| sha(&p["ops"]))
            .collect();
        assert_eq!(
            serde_json::to_value(&shas).expect("json"),
            c["ops_sha256"],
            "{nome}: o desenho de alguma folha mudou"
        );
    }
}

#[test]
fn esperado_a_mao() {
    let g = golden();
    for c in g["casos"].as_array().expect("casos") {
        let d = gerar(c);
        for (ponteiro, v) in c["esperado"].as_object().expect("esperado") {
            let obtido = d.pointer(ponteiro).unwrap_or(&Value::Null);
            assert_eq!(obtido, v, "{} {ponteiro}", texto(c, "nome"));
        }
    }
}

#[test]
fn recusas() {
    let g = golden();
    for r in g["recusas"].as_array().expect("recusas") {
        let erro = danfe::dados(texto(r, "xml").as_bytes(), &op(&r["opcoes"], None))
            .expect_err(texto(r, "nome"));
        assert_eq!(erro.to_string(), texto(r, "erro"), "{}", texto(r, "nome"));
    }
    let epec = caso(&g, "epec");
    let e = danfe::dados(texto(epec, "xml").as_bytes(), &Opcoes::default()).unwrap_err();
    assert_eq!(e, ErroDanfe::EpecSemProtocolo);
    let e = danfe::dados(
        texto(epec, "xml").as_bytes(),
        &Opcoes {
            protocolo_epec: Some("123"),
            ..Opcoes::default()
        },
    )
    .unwrap_err();
    assert_eq!(e, ErroDanfe::EpecProtocoloInvalido);
}

#[test]
fn o_leiaute_automatico_segue_a_vigencia_da_nt() {
    let g = golden();
    assert_eq!(gerar(caso(&g, "ibscbs_auto_rtc"))["leiaute"], "rtc");
    assert_eq!(
        gerar(caso(&g, "ibscbs_antes_da_vigencia_moc"))["leiaute"],
        "moc"
    );
    assert_eq!("moc".parse::<Leiaute>(), Ok(Leiaute::Moc));
    assert!("outro".parse::<Leiaute>().is_err());
}

/// Barras de uma operacao: (larguras, modulo em mm, altura em mm, x e largura da caixa nao se sabe: so' o total).
fn barras_da_folha(d: &Value) -> Vec<(String, f64, f64)> {
    operacoes(d, 0)
        .iter()
        .filter(|o| o["t"] == "barras")
        .map(|o| {
            (
                texto(o, "p").to_string(),
                o["m"].as_f64().expect("m") * 10.0,
                o["h"].as_f64().expect("h") * 10.0,
            )
        })
        .collect()
}

#[test]
fn as_barras_decodificam_na_chave_e_cumprem_o_item_2_do_anexo_ii() {
    let g = golden();
    for c in g["casos"].as_array().expect("casos") {
        let nome = texto(c, "nome");
        let d = gerar(c);
        let chave: String = texto(&d, "chave")
            .chars()
            .filter(char::is_ascii_digit)
            .collect();
        let b = barras_da_folha(&d);
        assert_eq!(b[0].0, texto(&d, "chave_barras"));
        assert_eq!(
            barras::decodificar(&b[0].0).expect("decodifica"),
            chave,
            "{nome}"
        );
        for (p, modulo, altura) in &b {
            assert!(
                *modulo >= 0.2,
                "{nome}: modulo de {modulo} mm abaixo de 0,2 mm"
            );
            assert!(
                *altura >= 8.0,
                "{nome}: barras de {altura} mm abaixo de 0,8 cm"
            );
            let largura = barras::modulos(p) as f64 * modulo;
            assert!(
                largura >= 60.0 - 20.0 * modulo,
                "{nome}: codigo de {largura} mm"
            );
        }
        if chave.len() == 44 && d["campo1"]["barras"].is_null() {
            // 22 simbolos de 11 modulos, o Start C, o DV e o Stop (Anexo II, item 2)
            assert_eq!(barras::modulos(&b[0].0), 22 * 11 + 11 + 11 + 13, "{nome}");
        }
    }
}

/// DV do modulo 11 da chave, calculado aqui de forma independente da biblioteca.
fn dv11(base: &str) -> u32 {
    let soma: u32 = base
        .bytes()
        .rev()
        .enumerate()
        .map(|(i, c)| u32::from(c - b'0') * (2 + (i as u32) % 8))
        .sum();
    let r = soma % 11;
    if r < 2 {
        0
    } else {
        11 - r
    }
}

#[test]
fn o_codigo_de_dados_da_contingencia_fs_da_tem_os_campos_do_item_3_9_2() {
    let g = golden();
    let d = gerar(caso(&g, "fs_da"));
    let b = barras_da_folha(&d);
    assert_eq!(b.len(), 2, "chave e dados");
    let dados = barras::decodificar(&b[1].0).expect("decodifica");
    assert_eq!(dados.len(), 36);
    assert_eq!(&dados[0..2], "35", "cUF do destinatario");
    assert_eq!(&dados[2..3], "5", "tpEmis");
    assert_eq!(
        &dados[3..17],
        "00052998224725",
        "CPF do destinatario com zeros a esquerda"
    );
    assert_eq!(&dados[17..31], "00000000003180", "vNF em centavos");
    assert_eq!(&dados[31..32], "2", "sem destaque de ICMS proprio");
    assert_eq!(&dados[32..33], "2", "sem destaque de ICMS ST");
    assert_eq!(&dados[33..35], "03", "dia da emissao");
    assert_eq!(dados[35..].parse::<u32>().expect("dv"), dv11(&dados[..35]));
    let numerico: String = d["campo2"][1]
        .as_str()
        .expect("campo 2")
        .split(' ')
        .collect();
    assert_eq!(numerico, dados, "o campo 2 e' a representacao numerica");
}

#[test]
fn medidas_do_anexo_ii_nas_operacoes() {
    let g = golden();
    for c in g["casos"].as_array().expect("casos") {
        let nome = texto(c, "nome");
        let d = gerar(c);
        let n = d["paginas"].as_array().expect("paginas").len();
        assert_eq!(
            n as u64,
            d["plano"]["folhas"].as_u64().expect("folhas"),
            "{nome}"
        );
        for f in 0..n {
            let (mut min_x, mut max_x, mut max_y) = (f64::MAX, 0.0_f64, 0.0_f64);
            for o in operacoes(&d, f) {
                match texto(o, "t") {
                    "ret" => {
                        min_x = min_x.min(o["x"].as_f64().expect("x"));
                        max_x =
                            max_x.max(o["x"].as_f64().expect("x") + o["w"].as_f64().expect("w"));
                        max_y =
                            max_y.max(o["y"].as_f64().expect("y") + o["h"].as_f64().expect("h"));
                    }
                    "lin" => {
                        min_x = min_x
                            .min(o["x1"].as_f64().expect("x1"))
                            .min(o["x2"].as_f64().expect("x2"));
                        max_x = max_x
                            .max(o["x1"].as_f64().expect("x1"))
                            .max(o["x2"].as_f64().expect("x2"));
                        max_y = max_y
                            .max(o["y1"].as_f64().expect("y1"))
                            .max(o["y2"].as_f64().expect("y2"));
                    }
                    "txt" => assert!(
                        o["s"].as_f64().expect("s") >= 5.0,
                        "{nome}: texto de {} pt (minimo do Anexo II: 5 pt)",
                        o["s"]
                    ),
                    _ => {}
                }
            }
            // item 3.6.2: margens de 0,2 a 0,8 cm nas laterais, em cima e embaixo (A4: 21,0 x 29,7 cm)
            assert!(
                (0.2..=0.8).contains(&min_x),
                "{nome} folha {f}: margem esquerda {min_x} cm"
            );
            assert!(
                (0.2..=0.8).contains(&(21.0 - max_x)),
                "{nome} folha {f}: margem direita {} cm",
                21.0 - max_x
            );
            assert!(
                29.7 - max_y >= 0.2,
                "{nome} folha {f}: margem inferior {} cm",
                29.7 - max_y
            );
        }
    }
}

#[test]
fn corpos_minimos_do_item_3_7_nos_blocos_principais() {
    let g = golden();
    let d = gerar(caso(&g, "simples"));
    let tam = |t: &str| -> Vec<f64> {
        operacoes(&d, 0)
            .iter()
            .filter(|o| o["t"] == "txt" && o["txt"] == t)
            .map(|o| o["s"].as_f64().expect("s"))
            .collect()
    };
    assert!(tam("DANFE")[0] >= 12.0, "3.7.4: DANFE em 12 pt ou mais");
    assert!(
        tam("LOJA DE TESTE LTDA")[0] >= 12.0,
        "3.7.6: razao social em 12 pt ou mais"
    );
    assert!(
        tam("VENDA")[0] >= 10.0,
        "3.7.9: demais campos em 10 pt ou mais"
    );
    assert!(tam("CLIENTE TESTE")[0] >= 10.0);
    assert!(
        tam("NATUREZA DA OPERAÇÃO")[0] >= 6.0,
        "3.7.3: rotulo em 6 pt ou mais"
    );
    assert!(
        tam("Cafe torrado 500g")[0] >= 6.0,
        "3.7.7: item em 6 pt ou mais"
    );
    for o in operacoes(&d, 0).iter().filter(|o| o["t"] == "txt") {
        let t = texto(o, "txt");
        if t.starts_with("3526 ") {
            assert!(o["b"].as_bool().expect("b"), "3.7.5: chave em negrito");
        }
    }
}

// ---------------------------------------------------------------- PDF

fn find(palheiro: &[u8], agulha: &[u8]) -> Option<usize> {
    palheiro.windows(agulha.len()).position(|w| w == agulha)
}

fn paginas_do_pdf(pdf: &[u8]) -> usize {
    pdf.windows(b"/Type/Page".len() + 1)
        .filter(|w| w.starts_with(b"/Type/Page") && w[b"/Type/Page".len()] != b's')
        .count()
}

#[test]
fn pdf_de_verdade_com_as_folhas_do_plano() {
    let g = golden();
    for c in g["casos"].as_array().expect("casos") {
        let nome = texto(c, "nome");
        let d = gerar(c);
        let pdf = danfe::pdf(texto(c, "xml").as_bytes(), &op(&c["opcoes"], None)).expect("pdf");
        assert!(pdf.starts_with(b"%PDF-"), "{nome}");
        assert_eq!(
            paginas_do_pdf(&pdf) as u64,
            d["plano"]["folhas"].as_u64().expect("folhas"),
            "{nome}: folhas do PDF"
        );
        let titulo = format!("DANFE {}", texto(&d, "titulo").trim_start_matches("DANFE "));
        assert!(
            find(&pdf, titulo.as_bytes()).is_some() || find(&pdf, b"/Title").is_some(),
            "{nome}"
        );
        assert!(
            find(&pdf, b"/ToUnicode").is_some(),
            "{nome}: sem texto extraivel"
        );
        for rastro in [&b"\\Users\\"[..], b"/Users/", b"/home/", b"/tmp/"] {
            assert!(find(&pdf, rastro).is_none(), "{nome}: rastro de maquina");
        }
    }
}

#[test]
fn mesma_entrada_gera_os_mesmos_bytes() {
    let g = golden();
    for nome in ["varias_folhas", "ibscbs_forcado_rtc", "fs_da"] {
        let c = caso(&g, nome);
        let a = danfe::pdf(texto(c, "xml").as_bytes(), &op(&c["opcoes"], None)).expect("pdf");
        let b = danfe::pdf(texto(c, "xml").as_bytes(), &op(&c["opcoes"], None)).expect("pdf");
        assert_eq!(a, b, "{nome}: o PDF nao e' deterministico");
    }
}

#[test]
fn a_fonte_e_a_liberation_serif_em_subconjunto() {
    let g = golden();
    let c = caso(&g, "simples");
    let pdf = danfe::pdf(texto(c, "xml").as_bytes(), &Opcoes::default()).expect("pdf");
    let nomes = regex::bytes::Regex::new(r"/BaseFont/([A-Z]{6})\+(LiberationSerif(?:-Bold)?)/")
        .expect("padrao valido");
    let mut achados: Vec<String> = nomes
        .captures_iter(&pdf)
        .map(|c| String::from_utf8_lossy(&c[2]).into_owned())
        .collect();
    achados.sort();
    achados.dedup();
    assert_eq!(achados, ["LiberationSerif", "LiberationSerif-Bold"]);
    assert!(find(&pdf, b"LiberationSans").is_none());
}

#[test]
fn logotipo_do_emitente_opcional() {
    let g = golden();
    let c = caso(&g, "simples");
    let png = std::fs::read(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("dados/danfse_logo_nfse.png"),
    )
    .expect("logo");
    let sem = danfe::pdf(texto(c, "xml").as_bytes(), &Opcoes::default()).expect("pdf");
    let com = danfe::pdf(
        texto(c, "xml").as_bytes(),
        &Opcoes {
            logo: Some(&png),
            ..Opcoes::default()
        },
    )
    .expect("pdf");
    assert!(find(&sem, b"/Subtype/Image").is_none());
    assert!(find(&com, b"/Subtype/Image").is_some());
    let d = danfe::dados(
        texto(c, "xml").as_bytes(),
        &Opcoes {
            logo: Some(&png),
            ..Opcoes::default()
        },
    )
    .expect("dados");
    assert!(operacoes(&d, 0).iter().any(|o| o["t"] == "logo"));
}

#[test]
fn sem_canhoto_o_quadro_dos_itens_cresce() {
    let g = golden();
    let c = caso(&g, "simples");
    let com = danfe::dados(texto(c, "xml").as_bytes(), &Opcoes::default()).expect("dados");
    let sem = danfe::dados(
        texto(c, "xml").as_bytes(),
        &Opcoes {
            canhoto: false,
            ..Opcoes::default()
        },
    )
    .expect("dados");
    let topo = |d: &Value| d["plano"]["topo_itens"].as_f64().expect("topo");
    assert!(
        (topo(&com) - topo(&sem) - 21.2).abs() < 1e-6,
        "{} {}",
        topo(&com),
        topo(&sem)
    );
}

#[test]
fn nota_cancelada_por_evento_ganha_a_marca() {
    let g = golden();
    let c = caso(&g, "simples");
    let d = danfe::dados(
        texto(c, "xml").as_bytes(),
        &Opcoes {
            cancelada: true,
            ..Opcoes::default()
        },
    )
    .expect("dados");
    assert_eq!(d["marca"][0][0], "NOTA CANCELADA");
}

#[test]
fn issqn_so_aparece_quando_a_nota_tem_o_grupo() {
    let g = golden();
    let c = caso(&g, "simples");
    assert!(gerar(c)["issqn"].is_null());
    // a montagem nao produz ISSQNtot: o grupo entra a mao no XML
    let xml = texto(c, "xml").replace(
        "</ICMSTot>",
        "</ICMSTot><ISSQNtot><vServ>31.80</vServ><vBC>31.80</vBC><vISS>1.59</vISS></ISSQNtot>",
    );
    let d = danfe::dados(xml.as_bytes(), &Opcoes::default()).expect("dados");
    assert_eq!(d["issqn"]["vISS"], "1,59");
    assert_eq!(d["issqn"]["vServ"], "31,80");
    let pdf = danfe::pdf_de(&d, &Opcoes::default()).expect("pdf");
    assert!(pdf.starts_with(b"%PDF-"));
}

/// NT 2026.010 v1.10, item 4.6: o `modFrete` (X02) e' dado do quadro do transporte. Com frete de 0 a 4 o quadro sai mesmo
/// sem transportadora, placa e volumes; "sem transporte" (9) e sem mais nada, nao sai.
#[test]
fn o_frete_sem_transportadora_sai_no_quadro_do_transporte() {
    let g = golden();
    let c = caso(&g, "ibscbs_auto_rtc");
    let x = texto(c, "xml");
    assert!(x.contains("<transp><modFrete>0</modFrete></transp>"));
    let com = |transp: &str| {
        let x = x.replacen("<transp><modFrete>0</modFrete></transp>", transp, 1);
        let d = rtc_de(c, &x);
        let desenhado = d["paginas"][0]["ops"]
            .to_string()
            .contains("TRANSPORTADOR / VOLUMES TRANSPORTADOS");
        assert_eq!(d["rtc"]["transporte"], desenhado, "{transp}");
        (desenhado, texto(&d["transporte"], "frete").to_string())
    };
    for (modal, frete) in [
        ("0", "0-Remetente"),
        ("1", "1-Destinatário"),
        ("2", "2-Terceiros"),
        ("3", "3-Próprio Remetente"),
        ("4", "4-Próprio Destinatário"),
    ] {
        let t = format!("<transp><modFrete>{modal}</modFrete></transp>");
        assert_eq!(com(&t), (true, frete.to_string()), "modFrete {modal}");
    }
    assert!(!com("<transp><modFrete>9</modFrete></transp>").0);
    assert!(!com("").0);
    // com volumes o quadro sai em qualquer modalidade
    assert!(com("<transp><modFrete>9</modFrete><vol><qVol>2</qVol></vol></transp>").0);
}

/// PNG so' com o cabecalho (`IHDR` RGBA 8 bits de `largura` x `altura`) e um `IDAT` vazio: o tamanho declarado nao
/// precisa de pixels para existir, e e' ele que o decodificador reservaria inteiro.
fn png_declarado(largura: u32, altura: u32) -> Vec<u8> {
    fn crc32(bytes: &[u8]) -> u32 {
        let mut c = 0xFFFF_FFFFu32;
        for &b in bytes {
            c ^= u32::from(b);
            for _ in 0..8 {
                c = if c & 1 == 1 {
                    0xEDB8_8320 ^ (c >> 1)
                } else {
                    c >> 1
                };
            }
        }
        !c
    }
    fn bloco(saida: &mut Vec<u8>, tipo: &[u8; 4], dados: &[u8]) {
        saida.extend_from_slice(&u32::try_from(dados.len()).expect("bloco").to_be_bytes());
        let mut corpo = tipo.to_vec();
        corpo.extend_from_slice(dados);
        saida.extend_from_slice(&corpo);
        saida.extend_from_slice(&crc32(&corpo).to_be_bytes());
    }
    let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut ihdr = largura.to_be_bytes().to_vec();
    ihdr.extend_from_slice(&altura.to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);
    bloco(&mut png, b"IHDR", &ihdr);
    bloco(
        &mut png,
        b"IDAT",
        &[0x78, 0x9C, 0x03, 0x00, 0x00, 0x00, 0x00, 0x01],
    );
    bloco(&mut png, b"IEND", &[]);
    png
}

#[test]
fn logotipo_grande_demais_e_recusado_antes_de_decodificar() {
    let g = golden();
    let c = caso(&g, "simples");
    // 60000 x 60000 RGBA = 14,4 GB de pixels declarados num arquivo de 70 bytes
    for (w, h) in [(2049, 10), (10, 2049), (60_000, 60_000)] {
        let png = png_declarado(w, h);
        let r = danfe::pdf(
            texto(c, "xml").as_bytes(),
            &Opcoes {
                logo: Some(&png),
                ..Opcoes::default()
            },
        );
        match r {
            Err(ErroDanfe::Pdf(m)) => assert!(m.contains("2048"), "{w}x{h}: {m}"),
            outro => panic!(
                "{w}x{h}: esperava recusa do logotipo, veio {:?}",
                outro.map(|p| p.len())
            ),
        }
    }
    // no limite passa pelo teto (o IDAT vazio falha depois, na decodificacao, com outro motivo)
    for (w, h) in [(2048, 1), (1, 2048)] {
        let png = png_declarado(w, h);
        let r = danfe::pdf(
            texto(c, "xml").as_bytes(),
            &Opcoes {
                logo: Some(&png),
                ..Opcoes::default()
            },
        );
        if let Err(ErroDanfe::Pdf(m)) = &r {
            assert!(!m.contains("maximo"), "{w}x{h} recusado pelo teto: {m}");
        }
    }
}

/// NT 2026.013 v1.00 (campos em producao em 02/02/2027): base, aliquota e valor do IS dentro do `gIS` saem no quadro
/// do item igual ao leiaute do PL_010i (filhos diretos do `IS`), nunca zerados. Valores ficticios.
#[test]
fn o_is_dentro_do_gis_sai_no_quadro_do_item_como_o_do_pl_010i() {
    let g = golden();
    let c = caso(&g, "ibscbs_auto_rtc");
    let trib = |is: &str| {
        let x = texto(c, "xml");
        assert!(x.contains("</imposto>") && !x.contains("<IS>"));
        let x = x.replacen("</imposto>", &format!("{is}</imposto>"), 1);
        let d = danfe::dados(x.as_bytes(), &op(&c["opcoes"], None)).expect("dados");
        d["rtc"]["itens"][0]["trib"].clone()
    };
    let velho = trib(
        "<IS><CSTIS>000</CSTIS><cClassTribIS>000001</cClassTribIS><vBCIS>10.00</vBCIS><pIS>5.0000</pIS>\
         <vIS>0.50</vIS></IS>",
    );
    let novo = trib(
        "<IS><CSTIS>000</CSTIS><cClassTribIS>000001</cClassTribIS><gIS><vBCIS>10.00</vBCIS><pIS>5.0000</pIS>\
         <vIS>0.50</vIS><gTribRegular><CSTRegIS>200</CSTRegIS><cClassTribRegIS>200001</cClassTribRegIS>\
         <pAliqEfetRegIS>5.0000</pAliqEfetRegIS><vTribRegIS>0.50</vTribRegIS></gTribRegular></gIS></IS>",
    );
    assert_eq!(novo, velho);
    assert_eq!(novo["bases"][2], serde_json::json!(["IS", "10,00"]));
    assert_eq!(novo["valores"][2][1], serde_json::json!(["IS", "0,50"]));
    assert_eq!(novo["aliquotas"][2][1][0], "IS");
    assert_ne!(novo["aliquotas"][2][1], trib("")["aliquotas"][2][1]);
}

/// `1.234,56` em centavos.
fn centavos(v: &Value) -> i64 {
    let s = v.as_str().expect("valor").replace(['.', ','], "");
    s.parse().expect("numero")
}

fn rtc_de(c: &Value, xml: &str) -> Value {
    danfe::dados(xml.as_bytes(), &op(&c["opcoes"], None)).expect("dados")
}

/// NT 2026.010 v1.10, itens 4.9 a 4.11: o total impresso e' o `vNFTot`; as parcelas comerciais do quadro (com o IPI,
/// que fica fora dele) o reconstituem sem centavo de sobra neste caso, cada item e' a quantidade vezes o unitario
/// impresso e o canhoto traz o mesmo total.
#[test]
fn os_valores_comerciais_fecham_no_vnftot_e_vao_ao_canhoto() {
    let g = golden();
    let d = gerar(caso(&g, "rtc_valores_comerciais"));
    let r = &d["rtc"];
    let t: Vec<i64> = (0..5).map(|i| centavos(&r["totais"][i][1])).collect();
    let ipi = centavos(&r["icmsipi"][4][1]);
    assert_eq!(t[0] + t[1] + t[2] - t[3] + t[4] + ipi, centavos(&r["vnf"]));
    let itens = r["itens"].as_array().expect("itens");
    assert_eq!(
        itens.iter().map(|it| centavos(&it["vtot"])).sum::<i64>(),
        t[0]
    );
    assert!(texto(&d, "canhoto_texto").contains("VALOR TOTAL: R$ 1.430,87"));
    // item 4.12: os tributos continuam os do XML
    let auto = gerar(caso(&g, "ibscbs_auto_rtc"));
    for (a, b) in itens
        .iter()
        .zip(auto["rtc"]["itens"].as_array().expect("itens"))
    {
        assert_eq!(a["trib"], b["trib"]);
    }
}

/// Sem fechamento (soma dos tributos dos itens diferente de `vNFTot - vNF`), com item fora do total ou sem `vNFTot`, o
/// DANFE imprime os valores do XML; o total da nota segue o `vNFTot` quando ele existe (item 4.11).
#[test]
fn nota_que_nao_fecha_imprime_os_valores_do_xml() {
    let g = golden();
    let c = caso(&g, "rtc_valores_comerciais");
    let x = texto(c, "xml");
    let xml_puro = |d: &Value, vnf: &str| {
        assert_eq!(d["rtc"]["valores_comerciais"], false);
        assert_eq!(d["rtc"]["itens"][0]["vun"], "123,4567");
        assert_eq!(d["rtc"]["itens"][0]["vtot"], "1.234,57");
        assert_eq!(d["rtc"]["totais"][0][1], "1.349,07");
        assert_eq!(d["rtc"]["totais"][3][1], "4,57");
        assert_eq!(d["rtc"]["vnf"], vnf);
    };
    let um_centavo = x.replacen("<vNFTot>1430.87</vNFTot>", "<vNFTot>1430.88</vNFTot>", 1);
    xml_puro(&rtc_de(c, &um_centavo), "1.430,88");
    let fora = x.replacen("<indTot>1</indTot>", "<indTot>0</indTot>", 1);
    assert_ne!(fora, x);
    xml_puro(&rtc_de(c, &fora), "1.430,87");
    // item com tributo e sem valor a repartir (desconto de 100% e acima do valor do item)
    for desc in ["50.00", "60.00"] {
        let ruim = x.replacen(
            "<vUnTrib>50.0000000000</vUnTrib><indTot>",
            &format!("<vUnTrib>50.0000000000</vUnTrib><vDesc>{desc}</vDesc><indTot>"),
            1,
        );
        assert_ne!(ruim, x);
        xml_puro(&rtc_de(c, &ruim), "1.430,87");
    }
    let sem = x.replacen("<vNFTot>1430.87</vNFTot>", "", 1);
    assert_ne!(sem, x);
    let d = rtc_de(c, &sem);
    xml_puro(&d, "1.419,73");
    assert!(texto(&d, "canhoto_texto").contains("VALOR TOTAL: R$ 1.419,73"));
}

/// NT 2026.010 v1.10, item 4.4: o grupo monofasico toma o lugar do IBS/CBS geral no item; Ad Rem com a aliquota em
/// reais, sem `%`, e Ad Valorem com `%`. Item 4.5: o IS Ad Rem so' aparece com o `adRemIS`.
#[test]
fn o_monofasico_toma_o_lugar_do_ibs_cbs_geral_e_o_ad_rem_sai_sem_porcento() {
    let g = golden();
    let d = gerar(caso(&g, "rtc_monofasico_is_ad_rem"));
    let itens = d["rtc"]["itens"].as_array().expect("itens");
    for it in &itens[2..] {
        let t = it["trib"].to_string();
        for geral in ["\"IBS / CBS\"", "\"IBS UF\"", "\"IBS MUN\"", "\"CBS\""] {
            assert!(!t.contains(geral), "{geral} no item monofasico: {t}");
        }
        for linha in it["trib"]["aliquotas"].as_array().expect("aliquotas") {
            for p in linha.as_array().expect("linha") {
                let v = p[1].as_str().expect("valor");
                assert!(
                    v.starts_with("R$ ") != v.ends_with('%'),
                    "aliquota ou em reais ou em %: {p}"
                );
            }
        }
    }
    let sem_rem = itens[1]["trib"]["bases"].to_string();
    assert!(!sem_rem.contains("IS ESPEC."), "{sem_rem}");
    assert!(itens[0]["trib"]["bases"].to_string().contains("IS ESPEC."));
}

/// NT 2026.010, itens 4.8 a 4.13: o preco sai com os tributos; quando a nota nao deixa deriva-lo, o DANFE avisa.
#[test]
fn o_danfe_com_os_precos_sem_os_tributos_avisa() {
    let g = golden();
    let c = caso(&g, "rtc_valores_comerciais");
    let x = texto(c, "xml");
    assert_eq!(gerar(c)["rtc"].get("precos_sem_tributos"), None);
    let fora = x.replacen("<indTot>1</indTot>", "<indTot>0</indTot>", 1);
    assert_ne!(fora, x);
    let d = rtc_de(c, &fora);
    assert_eq!(d["rtc"]["valores_comerciais"], false);
    assert_eq!(d["rtc"]["precos_sem_tributos"], true);
    // vNFTot igual ao vNF: o preco do XML e' o preco
    let igual = fora.replace("<vNFTot>1430.87</vNFTot>", "<vNFTot>1419.73</vNFTot>");
    assert_ne!(igual, fora);
    assert_eq!(rtc_de(c, &igual)["rtc"].get("precos_sem_tributos"), None);
}

/// O quadro dos produtos fecha no que a nota cobra pelos itens (soma de `vProd - vDesc + vFrete + vSeg + vOutro` com os
/// tributos por fora): o centavo de arredondamento das parcelas ou do item cujo `vProd` nao e' quantidade vezes
/// unitario vai para a maior parcela; sem parcela que o receba, valores do XML (revisao cega de 662da32).
#[test]
fn o_centavo_de_arredondamento_vai_para_a_maior_parcela() {
    let g = golden();
    let c = caso(&g, "rtc_valores_comerciais");
    let x = texto(c, "xml");
    let impresso = |d: &Value| {
        let t: Vec<i64> = (0..5)
            .map(|i| centavos(&d["rtc"]["totais"][i][1]))
            .collect();
        t[0] + t[1] + t[2] - t[3] + t[4]
    };
    // soma dos S (1.358,00) + tributos por fora (11,14) = 1.369,14 no caso guardado
    assert_eq!(impresso(&gerar(c)), 136_914);
    // item 4 com frete e seguro de 50,00: cada parcela vezes 150,50/150 arredonda para cima (50,17 x 3 = 150,51)
    let parcelas = x.replacen(
        "<vUnTrib>50.0000000000</vUnTrib><indTot>",
        "<vUnTrib>50.0000000000</vUnTrib><vFrete>50.00</vFrete><vSeg>50.00</vSeg><indTot>",
        1,
    );
    assert_ne!(parcelas, x);
    let d = rtc_de(c, &parcelas);
    assert_eq!(d["rtc"]["valores_comerciais"], true);
    assert_eq!(impresso(&d), 136_914 + 10_000);
    assert_eq!(d["rtc"]["itens"][3]["vtot"], "50,17");
    assert_eq!(
        d["rtc"]["totais"][1][1], "60,24",
        "o frete (a maior) leva o centavo"
    );
    // item 3 com vUnCom 19,99 e vProd 60,00: nenhuma casa de 2 a 4 da' 3 x unitario = 60,60 (sai 60,57)
    let item = x.replacen(
        "<vUnCom>20.0000000000</vUnCom>",
        "<vUnCom>19.9900000000</vUnCom>",
        1,
    );
    assert_ne!(item, x);
    let d = rtc_de(c, &item);
    assert_eq!(d["rtc"]["itens"][2]["vtot"], "60,57");
    assert_eq!(impresso(&d), 136_914);
    assert_eq!(d["rtc"]["totais"][1][1], "10,11");
    // com desconto de 20,00 no item 4 o desconto vira a maior parcela e leva os 3 centavos com o sinal dele
    let desconto = item.replacen(
        "<vUnTrib>50.0000000000</vUnTrib><indTot>",
        "<vUnTrib>50.0000000000</vUnTrib><vDesc>20.00</vDesc><indTot>",
        1,
    );
    assert_ne!(desconto, item);
    let d = rtc_de(c, &desconto);
    assert_eq!(impresso(&d), 136_914 - 2_000);
    assert_eq!(d["rtc"]["totais"][3][1], "24,91");
    assert_eq!(d["rtc"]["totais"][1][1], "10,08");
    // o mesmo sem frete, seguro, desconto e outras no item 1: nada recebe os 3 centavos -> valores do XML
    let sem_parcela = item.replacen(
        "<vFrete>10.00</vFrete><vSeg>2.50</vSeg><vDesc>4.57</vDesc><vOutro>1.00</vOutro>",
        "",
        1,
    );
    assert_ne!(sem_parcela, item);
    let d = rtc_de(c, &sem_parcela);
    assert_eq!(d["rtc"]["valores_comerciais"], false);
    assert_eq!(d["rtc"]["itens"][2]["vtot"], "60,00");
}
