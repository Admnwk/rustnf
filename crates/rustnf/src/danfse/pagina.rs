// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Pagina: as operacoes de desenho (retangulo, linha, texto, imagem, QR, marca d'agua) em cm, na ordem em que o
//! escritor de PDF as executa.

use serde_json::{json, Value};

use super::formato::{municipio_uf, traco};
use super::medidas::*;
use super::metrica::{caber, largura, limitar, quebrar};

struct Pagina {
    ops: Vec<Value>,
}

impl Pagina {
    fn ret(&mut self, x: f64, y: f64, w: f64, h: f64, cinza: bool, borda: f64) {
        self.ops.push(json!({"t": "ret", "x": r4(x), "y": r4(y), "w": r4(w), "h": r4(h), "cinza": cinza, "borda": borda}));
    }

    fn lin(&mut self, x1: f64, y1: f64, x2: f64, y2: f64) {
        self.ops.push(
            json!({"t": "lin", "x1": r4(x1), "y1": r4(y1), "x2": r4(x2), "y2": r4(y2), "esp": 0.5}),
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn txt(&mut self, x: f64, topo: f64, t: &str, tam: f64, b: bool, cor: &str, w: Option<f64>) {
        if t.trim().is_empty() {
            return;
        }
        let y = topo + tam * ASCENDENTE / CM;
        let x = match w {
            Some(w) => x + (w - largura(t, tam, b) / CM) / 2.0,
            None => x,
        };
        self.ops.push(
            json!({"t": "txt", "x": r4(x), "y": r4(y), "s": tam, "b": b, "cor": cor, "txt": t}),
        );
    }

    fn t(&mut self, x: f64, topo: f64, t: &str, tam: f64) {
        self.txt(x, topo, t, tam, false, "preto", None);
    }

    #[allow(clippy::too_many_arguments)]
    fn celula(
        &mut self,
        x: f64,
        topo: f64,
        w: f64,
        rot: &str,
        val: &str,
        t_rot: f64,
        d_rot: f64,
        d_val: f64,
        sombra: Option<(f64, f64)>,
    ) {
        let lg = w * CM - 2.0 * RECUO * CM;
        if let Some((dy, h)) = sombra {
            self.ret(x, topo + dy, w, h, true, 0.0);
        }
        if !rot.is_empty() {
            let r = caber(rot, t_rot, lg, true);
            self.txt(x + RECUO, topo + d_rot, &r, t_rot, true, "preto", None);
        }
        let v = caber(&traco(val), T_VAL, lg, false);
        self.t(x + RECUO, topo + d_val, &v, T_VAL);
    }

    fn campo(&mut self, col: usize, topo: f64, qtd: usize, rot: &str, val: &str, sombra: bool) {
        self.celula(
            COLS[col],
            topo,
            larg(col, qtd),
            rot,
            val,
            T_ROT,
            0.0,
            0.30,
            if sombra {
                Some((0.015, 0.64 - 0.015))
            } else {
                None
            },
        );
    }

    /// Campo de lista do DANFSe Especial (NT 008 v1.03, item 3.4.1, notas 5 e 6): um registro por linha, os `n`
    /// primeiros, e "(...)" na linha seguinte quando ficou algum de fora.
    #[allow(clippy::too_many_arguments)]
    fn lista(
        &mut self,
        col: usize,
        topo: f64,
        qtd: usize,
        rot: &str,
        vals: &[String],
        n: usize,
        mais: bool,
    ) {
        let n = n.min(vals.len());
        self.campo(
            col,
            topo,
            qtd,
            rot,
            vals.first().map_or("", String::as_str),
            false,
        );
        let lg = larg(col, qtd) * CM - 2.0 * RECUO * CM;
        let resto = vals[1.min(n)..n].iter().map(String::as_str);
        let sobra = (n < vals.len() || mais).then_some("(...)");
        for (i, v) in resto.chain(sobra).enumerate() {
            let v = caber(&traco(v), T_VAL, lg, false);
            self.t(
                COLS[col] + RECUO,
                topo + 0.30 + (i + 1) as f64 * passo_linha(),
                &v,
                T_VAL,
            );
        }
    }

    fn secao(&mut self, topo: f64, titulo: &str, h: f64, sombra: bool) {
        if sombra {
            self.ret(X0, topo, X2 - X0, h, true, 0.0);
        }
        self.txt(
            X0 + RECUO,
            topo + 0.07,
            titulo,
            T_BLOCO,
            true,
            "preto",
            None,
        );
        self.lin(X0, topo, XF, topo);
    }

    fn suprimido(&mut self, topo: f64, msg: &str, h: f64) {
        self.lin(X0, topo, XF, topo);
        self.lin(X0, topo + h, XF, topo + h);
        let w = (XF - X0) * CM - 2.0;
        let t = caber(msg, 7.5, w, false);
        self.txt(
            X0 + 1.0 / CM,
            topo + (h - 7.5 / CM) / 2.0,
            &t,
            7.5,
            false,
            "preto",
            Some(w / CM),
        );
    }
}

/// `especial`: NT 008 v1.03, item 3.1 e 3.4.1: sem o Indicador Municipal e com o documento numa coluna so'.
fn parte_pagina(p: &mut Pagina, topo: f64, pt: &Value, variante: &str, especial: bool) {
    p.secao(topo, s(&pt["titulo"]), 0.63, true);
    p.campo(
        1,
        topo,
        if variante == "dest" && !especial {
            2
        } else {
            1
        },
        "CNPJ / CPF / NIF",
        s(&pt["documento"]),
        false,
    );
    if variante != "dest" && !especial {
        p.campo(
            2,
            topo,
            1,
            "Indicador Municipal (Inscrição)",
            s(&pt["im"]),
            false,
        );
    }
    p.campo(3, topo, 1, "Telefone", s(&pt["telefone"]), false);
    p.campo(
        0,
        topo + 0.64,
        2,
        "Nome / Nome Empresarial",
        s(&pt["nome"]),
        false,
    );
    p.campo(
        2,
        topo + 0.64,
        1,
        "Município / Sigla UF",
        s(&pt["municipio_uf"]),
        false,
    );
    p.campo(
        3,
        topo + 0.64,
        1,
        "Código IBGE / CEP",
        s(&pt["ibge_cep"]),
        false,
    );
    p.campo(0, topo + 1.28, 2, "Endereço", s(&pt["endereco"]), false);
    p.campo(2, topo + 1.28, 2, "E-mail", s(&pt["email"]), false);
    if variante == "prest" {
        // NT 008 v1.03, Anexo I: SN (col 1), regime do SN (cols 2-3) e regime do IBS/CBS no SN (col 4)
        p.campo(
            0,
            topo + 1.92,
            1,
            "Simples Nacional na Data de Competência",
            s(&pt["simples_nacional"]),
            false,
        );
        p.campo(
            1,
            topo + 1.92,
            2,
            "Regime de Apuração Tributária pelo SN",
            s(&pt["regime_sn"]),
            false,
        );
        p.campo(
            3,
            topo + 1.92,
            1,
            "Reg. Apur. Tributária pelo SN para IBS/CBS",
            s(&pt["regime_ibscbs_sn"]),
            false,
        );
    }
}

fn coluna(v: &Value, k: &str) -> Vec<String> {
    v.as_array()
        .into_iter()
        .flatten()
        .map(|r| s(&r[k]).to_string())
        .collect()
}

fn n(v: &Value) -> usize {
    v.as_u64()
        .and_then(|x| usize::try_from(x).ok())
        .unwrap_or(0)
}

fn b(v: &Value) -> bool {
    v.as_bool().unwrap_or(false)
}

/// NT 008 v1.03, itens 3.1.2 a 3.1.4 e 3.4.1 (Anexo II): imoveis, bens moveis e operacoes de condominios. `d` e' o
/// deslocamento da descricao da operacao.
fn objeto_pagina(p: &mut Pagina, o: &Value, lo: &Value, d: f64) {
    let im = &o["imovel"];
    if b(&im["visivel"]) {
        let mut y = f(&lo["imovel"]) + d;
        p.secao(y, "IMÓVEIS OBJETO DA OPERAÇÃO", 0.63, true);
        p.campo(
            1,
            y,
            2,
            "Código IBGE / Município / Sigla UF",
            s(&im["municipio"]),
            false,
        );
        p.campo(
            3,
            y,
            1,
            "Data de Vencimento Original",
            s(&im["vencimento"]),
            false,
        );
        if b(&im["locacao"]) {
            y += 0.65;
            for (col, (rot, k)) in [
                ("Percentual de Copropriedade", "copropriedade"),
                ("Valor Total da Operação com Bem Imóvel", "valor_operacao"),
                ("Valor Total do Desconto Incondicionado", "desconto_incond"),
                ("Valor Total do Desconto Condicionado", "desconto_cond"),
            ]
            .iter()
            .enumerate()
            {
                p.campo(col, y, 1, rot, s(&im[*k]), false);
            }
        }
        let u = &im["unidades"];
        if u.as_array().is_some_and(|a| !a.is_empty()) {
            y += 0.65;
            let (q, mais) = (n(&lo["unidades"]), b(&im["mais"]));
            p.lista(
                0,
                y,
                3,
                "CIB(s) / Endereço(s)",
                &coluna(u, "local"),
                q,
                mais,
            );
            p.lista(
                3,
                y,
                1,
                "Inscrição(ões) Imobiliária(s)",
                &coluna(u, "inscricao"),
                q,
                mais,
            );
        }
    }
    let bm = &o["bens"];
    if b(&bm["visivel"]) {
        let y = f(&lo["bens"]) + d;
        p.secao(y, "BENS MÓVEIS OBJETO DA OPERAÇÃO", 0.63, true);
        let (it, q, mais) = (&bm["itens"], n(&lo["itens"]), b(&bm["mais"]));
        let y = y + 0.64;
        p.lista(
            0,
            y,
            1,
            "Código NCM do(s) Bem(ns) Móvel(is)",
            &coluna(it, "ncm"),
            q,
            mais,
        );
        p.lista(
            1,
            y,
            2,
            "Descrição do(s) Bem(ns) Móvel(is)",
            &coluna(it, "descricao"),
            q,
            mais,
        );
        p.lista(
            3,
            y,
            1,
            "Quantidade do(s) Bem(ns) Móvel(is)",
            &coluna(it, "quantidade"),
            q,
            mais,
        );
    }
    let cd = &o["condominio"];
    if b(&cd["visivel"]) {
        let y = f(&lo["condominio"]) + d;
        p.secao(y, "OPERAÇÕES DE CONDOMÍNIOS", 0.63, true);
        p.campo(
            3,
            y,
            1,
            "Data de Vencimento Original",
            s(&cd["vencimento"]),
            false,
        );
        let (cb, q, mais) = (
            &cd["cobrancas"],
            n(&lo["cobrancas"]),
            b(&cd["mais_cobrancas"]),
        );
        let y = y + 0.65;
        p.lista(0, y, 1, "Tipo(s) de Cobrança", &coluna(cb, "tipo"), q, mais);
        p.lista(
            1,
            y,
            2,
            "Descrição do(s) Tipo(s) de Cobrança",
            &coluna(cb, "descricao"),
            q,
            mais,
        );
        p.lista(
            3,
            y,
            1,
            "Valor da(s) Cobrança(s)",
            &coluna(cb, "valor"),
            q,
            mais,
        );
        let ds = &cd["descontos"];
        if ds.as_array().is_some_and(|a| !a.is_empty()) {
            let linhas = super::leiaute::linhas_lista(q, cb.as_array().map_or(0, Vec::len), mais);
            let y = y + 0.65 + linhas.saturating_sub(1) as f64 * passo_linha();
            let (q, mais) = (n(&lo["descontos"]), b(&cd["mais_descontos"]));
            p.lista(0, y, 1, "Tipo(s) de Desconto", &coluna(ds, "tipo"), q, mais);
            p.lista(
                1,
                y,
                2,
                "Descrição do(s) Tipo(s) de Desconto",
                &coluna(ds, "descricao"),
                q,
                mais,
            );
            p.lista(
                3,
                y,
                1,
                "Valor do(s) Desconto(s)",
                &coluna(ds, "valor"),
                q,
                mais,
            );
        }
    }
}

pub(super) fn operacoes(c: &Value, l: &Value, canhoto: bool) -> Vec<Value> {
    let mut p = Pagina { ops: Vec::new() };
    let (cab, ac) = (&c["cabecalho"], &c["acesso"]);
    let especial = c["especial"].as_bool().unwrap_or(false);
    p.ret(X0, 0.30, 20.40, 1.16, true, 0.0);
    p.ops
        .push(json!({"t": "img", "nome": "logo", "x": 0.49, "y": 0.44, "w": 4.00, "h": 0.85}));
    let titulo = if especial {
        "DANFSe Especial v1.0"
    } else {
        "DANFSe v2.1"
    };
    p.txt(X2, 0.35, titulo, 9.0, true, "preto", Some(10.19));
    p.txt(
        X2,
        0.65,
        "Documento Auxiliar da NFS-e",
        9.0,
        true,
        "preto",
        Some(10.19),
    );
    if cab["sem_validade"].as_bool().unwrap_or(false) {
        p.txt(
            X2,
            0.95,
            "NFS-e SEM VALIDADE JURÍDICA",
            9.0,
            true,
            "vermelho",
            Some(10.19),
        );
    }
    if especial {
        // NT 008 v1.03, item 3.4 e 3.4.1: "Operacao Nao Sujeita ao ISSQN" (8 pt, quadro em 0,30) e o tipo de ambiente
        // (6 pt, quadro em 0,90); sem municipio e sem ambiente gerador
        p.t(X4, 0.45, "Operação Não Sujeita ao ISSQN", 8.0);
        p.t(
            X4,
            1.10,
            &format!("Tipo de Ambiente: {}", s(&cab["tipo_ambiente"])),
            6.0,
        );
    } else {
        if !s(&cab["municipio"]).is_empty() || !s(&cab["uf"]).is_empty() {
            let m = format!(
                "Município: {}",
                municipio_uf(s(&cab["municipio"]), s(&cab["uf"]))
            );
            let m = caber(&m, 8.0, (XF - X4) * CM, false);
            p.t(X4, 0.45, &m, 8.0);
        }
        let a = format!("Ambiente Gerador: {}", s(&cab["ambiente_gerador"]));
        p.t(X4, 0.97, &caber(&a, 6.0, (XF - X4) * CM, false), 6.0);
        p.t(
            X4,
            1.22,
            &format!("Tipo de Ambiente: {}", s(&cab["tipo_ambiente"])),
            6.0,
        );
    }
    p.lin(X0, 1.48, XF, 1.48);
    p.celula(
        X0,
        1.48,
        15.30,
        "CHAVE DE ACESSO DA NFS-E",
        s(&ac["chave"]),
        7.0,
        0.0,
        0.30,
        None,
    );
    p.ops
        .push(json!({"t": "qr", "x": 17.39, "y": 1.58, "lado": 1.90}));
    let q0 = 17.39 + (1.90 - 4.72) / 2.0;
    for (i, t) in [
        "A autenticidade desta NFS-e pode ser verificada",
        "pela leitura deste código QR ou pela consulta da",
        "chave de acesso no portal nacional da NFS-e",
    ]
    .iter()
    .enumerate()
    {
        p.t(q0, 3.53 + i as f64 * 0.21, t, 6.0);
    }
    for (col, topo, rot, k) in [
        (0, 2.27, "NÚMERO DA NFS-E", "numero"),
        (1, 2.27, "COMPETÊNCIA DA NFS-E", "competencia"),
        (2, 2.27, "DATA E HORA DA EMISSÃO DA NFS-E", "emissao_nfse"),
        (0, 2.96, "NÚMERO DA DPS", "numero_dps"),
        (1, 2.96, "SÉRIE DA DPS", "serie_dps"),
        (2, 2.96, "DATA E HORA DA EMISSÃO DA DPS", "emissao_dps"),
    ] {
        p.celula(
            COLS[col],
            topo,
            larg(col, 1),
            rot,
            s(&ac[k]),
            7.0,
            0.0,
            0.30,
            None,
        );
    }
    for (col, rot, k, sombra) in [
        (0, "EMITENTE DA NFS-e", "emitente", true),
        (1, "SITUAÇÃO DA NFS-e", "situacao", false),
        (2, "FINALIDADE", "finalidade", false),
    ] {
        p.celula(
            COLS[col],
            3.65,
            larg(col, 1),
            rot,
            s(&ac[k]),
            7.0,
            0.06,
            0.36,
            if sombra { Some((0.015, 0.675)) } else { None },
        );
    }
    let pt = &c["partes"];
    parte_pagina(&mut p, 4.34, &pt["prestador"], "prest", especial);
    for (k, var) in [
        ("tomador", "toma"),
        ("destinatario", "dest"),
        ("intermediario", "interm"),
    ] {
        if pt[k]["visivel"].as_bool().unwrap_or(false) {
            parte_pagina(&mut p, f(&l[k]), &pt[k], var, especial);
        } else {
            p.suprimido(f(&l[k]), s(&pt[k]["mensagem"]), 0.40);
        }
    }
    let (sv, y) = (&c["servico"], f(&l["servico"]));
    // NT 008 v1.03, item 3.1.1 e 3.4.1: no Especial, "Operacao / Fornecimento", so' o codigo nacional, e as descricoes
    // do codigo (cols 1-2) e da NBS (cols 3-4)
    let rot = |padrao: &'static str, esp: &'static str| if especial { esp } else { padrao };
    p.secao(
        y,
        rot("SERVIÇO PRESTADO", "OPERAÇÃO / FORNECIMENTO"),
        0.63,
        true,
    );
    p.campo(
        1,
        y,
        1,
        rot(
            "Código de Tributação Nacional / Municipal",
            "Código de Tributação Nacional",
        ),
        s(&sv["codigo_trib"]),
        false,
    );
    p.campo(2, y, 1, "Código da NBS", s(&sv["nbs"]), false);
    p.campo(
        3,
        y,
        1,
        rot(
            "Local da Prestação / Sigla UF / País",
            "Local da Operação / Sigla UF / País",
        ),
        s(&sv["local_prestacao"]),
        false,
    );
    if especial {
        for (x, k) in [(X0, "descricao_trib"), (X3, "descricao_nbs")] {
            let t = caber(s(&sv[k]), T_VAL, (X3 - X0) * CM - 0.15 * CM, false);
            p.t(x + RECUO, y + 0.65, &t, T_VAL);
        }
    } else {
        let dt = caber(
            s(&sv["descricao_trib"]),
            T_VAL,
            (XF - X0) * CM - 0.15 * CM,
            false,
        );
        p.t(X0 + RECUO, y + 0.65, &dt, T_VAL);
    }
    // NT 008 v1.03, item 2.4.5: "Codigo da Atividade do Simples Nacional" (13,80), suprimida sem cAtvSN (nota 6)
    let atv = f(&l["servico_atividade"]);
    if atv > 0.0 {
        p.celula(
            X0,
            y + 1.05,
            XF - X0,
            "Código da Atividade do Simples Nacional",
            s(&sv["atividade_sn"]),
            T_ROT,
            0.0,
            0.30,
            None,
        );
    }
    let y = y + atv;
    p.txt(
        X0 + RECUO,
        y + 1.05,
        rot("Descrição do Serviço", "Descrição da Operação"),
        T_ROT,
        true,
        "preto",
        None,
    );
    for (i, t) in l["descricao"].as_array().into_iter().flatten().enumerate() {
        p.t(X0 + RECUO, y + 1.35 + i as f64 * passo_linha(), s(t), T_VAL);
    }
    let d = f(&l["desloc"]);
    let (mu, y) = (&c["municipal"], f(&l["municipal"]) + d);
    if especial {
        objeto_pagina(&mut p, &c["objeto"], &l["objeto"], d);
    } else if !mu["visivel"].as_bool().unwrap_or(false) {
        p.suprimido(y, s(&mu["mensagem"]), 0.32);
    } else {
        p.secao(y, "TRIBUTAÇÃO MUNICIPAL (ISSQN)", 0.63, true);
        p.campo(
            1,
            y,
            1,
            "Tipo de Tributação do ISSQN",
            s(&mu["trib_issqn"]),
            false,
        );
        p.campo(
            2,
            y,
            2,
            "Município / Sigla UF / País de Incidência do ISSQN",
            s(&mu["local_incidencia"]),
            false,
        );
        let linhas: [(f64, [(&str, &str); 4]); 3] = [
            (
                1.0,
                [
                    ("Regime Especial de Tributação do ISSQN", "reg_esp"),
                    ("Tipo de Imunidade do ISSQN", "imunidade"),
                    ("Suspensão da Exigibilidade do ISSQN", "suspensao"),
                    ("Número Processo Suspensão", "processo"),
                ],
            ),
            (
                2.0,
                [
                    ("Benefício Municipal", "beneficio"),
                    ("Cálculo do BM", "calculo_bm"),
                    ("Total de Ajustes (Deduções/Reduções)", "deducoes"),
                    ("Desconto Incondicionado", "desconto_incond"),
                ],
            ),
            (
                3.0,
                [
                    ("BC ISSQN", "bc"),
                    ("Alíquota Aplicada", "aliquota"),
                    ("Retenção do ISSQN", "retencao"),
                    ("ISSQN Apurado", "issqn"),
                ],
            ),
        ];
        for (n, campos) in linhas {
            for (col, (rot, k)) in campos.iter().enumerate() {
                p.campo(col, y + n * 0.65, 1, rot, s(&mu[*k]), false);
            }
        }
    }
    let (fe, y) = (&c["federal"], f(&l["federal"]) + d);
    p.secao(y, "TRIBUTAÇÃO FEDERAL (EXCETO CBS)", 0.63, true);
    p.campo(1, y, 1, "IRRF", s(&fe["irrf"]), false);
    p.campo(
        2,
        y,
        1,
        "Contribuição Previdenciária - Retida",
        s(&fe["cp"]),
        false,
    );
    p.campo(
        3,
        y,
        1,
        "Contribuições Sociais - Retidas",
        s(&fe["csll_ret"]),
        false,
    );
    if fe["exibir_pis_cofins"].as_bool().unwrap_or(false) {
        p.campo(
            0,
            y + 0.65,
            1,
            "PIS - Débito Apuração Própria",
            s(&fe["pis"]),
            false,
        );
        p.campo(
            1,
            y + 0.65,
            1,
            "COFINS - Débito Apuração Própria",
            s(&fe["cofins"]),
            false,
        );
        p.campo(
            2,
            y + 0.65,
            2,
            "Descrição Contrib. Sociais - Retidas",
            s(&fe["desc_ret"]),
            false,
        );
    }
    let (ib, y) = (&c["ibscbs"], f(&l["ibscbs"]) + d);
    p.secao(y, "TRIBUTAÇÃO IBS / CBS", 0.63, true);
    p.campo(1, y, 1, "CST / cClassTrib", s(&ib["cst_cclasstrib"]), false);
    p.campo(
        2,
        y,
        2,
        "Indicador de Operação / Código IBGE Incidência / Município Incidência / Sigla UF",
        s(&ib["indop_local"]),
        false,
    );
    let linhas: [(f64, [(&str, &str); 4]); 3] = [
        (
            0.64,
            [
                ("Ajustes da Base de Cálculo", "exclusoes"),
                ("Base de Cálculo Após Ajustes", "bc"),
                ("Red. Alíquota IBS / Red. Alíquota CBS", "red_aliq"),
                ("Alíquota IBS UF / IBS Mun", "aliq_uf_mun"),
            ],
        ),
        (
            1.29,
            [
                ("Alíq. Efetiva Municipal - IBS", "aliq_efet_mun"),
                ("Valor Apurado Municipal - IBS", "valor_mun"),
                ("Alíq. Efetiva Estadual - IBS", "aliq_efet_uf"),
                ("Valor Apurado Estadual - IBS", "valor_uf"),
            ],
        ),
        (
            1.94,
            [
                ("Valor Total Apurado - IBS", "valor_ibs"),
                ("Alíquota - CBS", "aliq_cbs"),
                ("Alíquota Efetiva - CBS", "aliq_efet_cbs"),
                ("Valor Total Apurado - CBS", "valor_cbs"),
            ],
        ),
    ];
    for (dy, campos) in linhas {
        for (col, (rot, k)) in campos.iter().enumerate() {
            p.campo(col, y + dy, 1, rot, s(&ib[*k]), false);
        }
    }
    // NT 008 v1.03, itens 2.1.11 e 2.4.5: bloco SIMPLES NACIONAL (suprimido para o nao optante, item 2.3.3)
    let sn = &c["simples"];
    if sn["visivel"].as_bool().unwrap_or(false) {
        let y = f(&l["simples"]) + d;
        p.secao(y, "SIMPLES NACIONAL", 0.63, true);
        p.campo(
            1,
            y,
            1,
            "Receita Bruta no Simples Nacional",
            s(&sn["receita_bruta"]),
            false,
        );
        if sn["linha_tributos"].as_bool().unwrap_or(false) {
            for (col, (rot, k)) in [
                ("Alíq. Total do IBS no Simples Nacional", "aliq_ibs"),
                ("Valor Apurado do IBS no Simples Nacional", "valor_ibs"),
                ("Alíq. da CBS no Simples Nacional", "aliq_cbs"),
                ("Valor Apurado da CBS no Simples Nacional", "valor_cbs"),
            ]
            .iter()
            .enumerate()
            {
                p.campo(col, y + 0.65, 1, rot, s(&sn[*k]), false);
            }
        }
    }
    let (to, y) = (&c["totais"], f(&l["totais"]) + d);
    p.secao(y, "VALOR TOTAL DA NFS-E", 0.67, true);
    p.campo(
        1,
        y,
        1,
        rot(
            "VALOR DA OPERAÇÃO / SERVIÇO",
            "VALOR DA OPER. / FORNECIMENTO",
        ),
        s(&to["valor_servico"]),
        false,
    );
    p.campo(
        2,
        y,
        1,
        "Desconto Incondicionado",
        s(&to["desconto_incond"]),
        false,
    );
    p.campo(
        3,
        y,
        1,
        "Desconto Condicionado",
        s(&to["desconto_cond"]),
        false,
    );
    p.campo(
        0,
        y + 0.69,
        1,
        rot(
            "Total das Retenções (ISSQN / Federais)",
            "Total das Retenções Federais",
        ),
        s(&to["retencoes"]),
        false,
    );
    p.campo(
        1,
        y + 0.69,
        1,
        "VALOR LÍQUIDO DA NFS-e",
        s(&to["liquido"]),
        false,
    );
    p.campo(2, y + 0.69, 1, "Total do IBS/CBS", s(&to["ibscbs"]), false);
    p.campo(
        3,
        y + 0.69,
        1,
        "VALOR LÍQUIDO DA NFS-e + IBS/CBS",
        s(&to["liquido_ibscbs"]),
        true,
    );
    let y = f(&l["complementares"]) + d;
    p.secao(y, "INFORMAÇÕES COMPLEMENTARES", 0.39, false);
    for (i, t) in l["complementares_linhas"]
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
    {
        p.t(
            X0 + RECUO,
            y + 0.41 + i as f64 * passo_compl(),
            s(t),
            T_COMPL,
        );
    }
    if canhoto {
        p.lin(X0, Y_CANHOTO, XF, Y_CANHOTO);
        p.lin(X0, Y_CANHOTO_FIM, XF, Y_CANHOTO_FIM);
        for x in [X0, X2, X3, XF] {
            p.lin(x, Y_CANHOTO, x, Y_CANHOTO_FIM);
        }
        p.txt(
            X0 + 2.0 / CM,
            28.21,
            "DATA CIENTIFICAÇÃO:",
            6.0,
            true,
            "preto",
            None,
        );
        p.txt(
            X2 + 2.0 / CM,
            28.21,
            "IDENTIFICAÇÃO E ASSINATURA",
            6.0,
            true,
            "preto",
            None,
        );
        p.txt(
            X3 + 2.0 / CM,
            28.21,
            "Nº NFS-e / CHAVE NFS-e",
            6.0,
            true,
            "preto",
            None,
        );
        let w = (XF - X3) * CM;
        let linhas = limitar(
            quebrar(
                &format!("{} / {}", s(&ac["numero"]), s(&ac["chave"])),
                6.5,
                w,
            ),
            2,
            6.5,
            w,
        );
        for (i, t) in linhas.iter().enumerate() {
            p.t(X3 + 2.0 / CM, 28.51 + i as f64 * 6.5 * 1.2 / CM, t, 6.5);
        }
    }
    p.ret(0.15, 0.15, 20.70, 29.40, false, 1.0);
    if !s(&c["marca_dagua"]).is_empty() {
        p.ops.push(json!({"t": "marca", "txt": s(&c["marca_dagua"]), "s": 60.0, "ang": 45.0, "cinza": 0.35, "opacidade": 0.35}));
    }
    p.ops
}
