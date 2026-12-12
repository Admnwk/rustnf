// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Leiaute: onde cada bloco comeca e quantas linhas a descricao do servico e as informacoes complementares ocupam.

use serde_json::{json, Value};

use super::conteudo::compl_com_totais;
use super::medidas::*;
use super::metrica::{caber, limitar, quebrar};

fn ajustar_compl(linhas: Vec<String>, linha_trib: &str, n: usize) -> Vec<String> {
    if linhas.len() <= n {
        return linhas;
    }
    let trib = quebrar(linha_trib, T_COMPL, larg_texto());
    let sobra = n.saturating_sub(trib.len());
    if sobra == 0 {
        return limitar(trib, n, T_COMPL, larg_texto());
    }
    let mut corpo: Vec<String> = linhas.into_iter().take(sobra).collect();
    let ult = corpo.len() - 1;
    corpo[ult] = caber(
        &format!("{}...", corpo[ult].trim_end_matches([' ', '|'])),
        T_COMPL,
        larg_texto(),
        false,
    );
    corpo.extend(trib);
    corpo
}

/// NT 008 v1.03, item 2.4.5: faltando linha, o `xInfComp` abrevia primeiro e os demais campos saem por completo. Busca
/// o maior `xInfComp` que cabe em `n` linhas; nem vazio coube = devolve o texto inteiro (o corte comum decide).
fn abreviar_inf_cont(co: &Value, linhas: Vec<String>, n: usize) -> Vec<String> {
    let ic = s(&co["inf_cont"]);
    if linhas.len() <= n || ic.is_empty() {
        return linhas;
    }
    let texto = |k: usize| {
        quebrar(
            &compl_com_totais(ic, Some(k), s(&co["resto"]), s(&co["linha_tributos"])),
            T_COMPL,
            larg_texto(),
        )
    };
    if texto(0).len() > n {
        return linhas;
    }
    let (mut ok, mut ruim) = (0, ic.chars().count());
    while ruim - ok > 1 {
        let m = (ok + ruim) / 2;
        if texto(m).len() <= n {
            ok = m;
        } else {
            ruim = m;
        }
    }
    texto(ok)
}

/// Linhas de uma lista com `n` registros mostrados de `total`: um por linha e, se ficou algum de fora, a linha "(...)"
/// (NT 008 v1.03, item 3.4.1, notas 5 e 6).
pub(super) fn linhas_lista(n: usize, total: usize, mais: bool) -> usize {
    n + usize::from(n < total || mais)
}

fn tam(v: &Value) -> usize {
    v.as_array().map_or(0, Vec::len)
}

fn vis(v: &Value) -> bool {
    v["visivel"].as_bool().unwrap_or(false)
}

/// As listas do DANFSe Especial (unidades imobiliarias, bens moveis, cobrancas, descontos): quantos registros cabem.
struct Listas {
    total: [usize; 4],
    mais: [bool; 4],
    n: [usize; 4],
}

impl Listas {
    fn de(o: &Value) -> Self {
        let v = [
            &o["imovel"]["unidades"],
            &o["bens"]["itens"],
            &o["condominio"]["cobrancas"],
            &o["condominio"]["descontos"],
        ];
        let total = v.map(tam);
        Listas {
            total,
            mais: [
                o["imovel"]["mais"].as_bool().unwrap_or(false),
                o["bens"]["mais"].as_bool().unwrap_or(false),
                o["condominio"]["mais_cobrancas"].as_bool().unwrap_or(false),
                o["condominio"]["mais_descontos"].as_bool().unwrap_or(false),
            ],
            n: total,
        }
    }

    fn extra(&self, i: usize) -> f64 {
        let l = linhas_lista(self.n[i], self.total[i], self.mais[i]);
        l.saturating_sub(1) as f64 * passo_linha()
    }

    /// Alturas dos blocos imoveis, bens moveis e condominios (item 3.4.1: linhas de 0,65 cm; cada registro a mais,
    /// uma linha de texto).
    fn alturas(&self, o: &Value) -> [f64; 3] {
        let im = &o["imovel"];
        let a_im = if vis(im) {
            0.65 + if im["locacao"].as_bool().unwrap_or(false) {
                0.65
            } else {
                0.0
            } + if self.total[0] > 0 {
                0.65 + self.extra(0)
            } else {
                0.0
            }
        } else {
            0.0
        };
        let a_bens = if vis(&o["bens"]) {
            0.64 + 0.65 + self.extra(1)
        } else {
            0.0
        };
        let a_cd = if vis(&o["condominio"]) {
            0.65 + 0.65
                + self.extra(2)
                + if self.total[3] > 0 {
                    0.64 + self.extra(3)
                } else {
                    0.0
                }
        } else {
            0.0
        };
        [a_im, a_bens, a_cd]
    }

    /// Tira um registro da lista mais longa (fica ao menos 1); `false` quando nada mais se tira.
    fn encolher(&mut self) -> bool {
        let i = (0..4).max_by_key(|&i| (self.n[i], 4 - i)).unwrap_or(0);
        if self.n[i] <= 1 {
            return false;
        }
        self.n[i] -= 1;
        true
    }
}

pub(super) fn leiaute(c: &Value, canhoto: bool) -> Value {
    let alt = |v: bool| if v { 1.94 } else { 0.40 };
    let pt = &c["partes"];
    let vis = |k: &str| pt[k]["visivel"].as_bool().unwrap_or(false);
    let tomador = 6.92;
    let destinatario = tomador + alt(vis("tomador"));
    let intermediario = destinatario + alt(vis("destinatario"));
    let servico = intermediario + alt(vis("intermediario"));
    // NT 008 v1.03, item 2.4.5: linha "Codigo da Atividade do Simples Nacional" (13,80) empurra a descricao (14,46) e o
    // resto; sem cAtvSN a linha some (nota 6) e fica o desenho da v2.0.
    let atividade = if s(&c["servico"]["atividade_sn"]).is_empty() {
        0.0
    } else {
        14.46 - 13.80
    };
    let municipal = servico + (14.43 - 12.74) + atividade;
    let especial = c["especial"].as_bool().unwrap_or(false);
    let o = &c["objeto"];
    let mut listas = Listas::de(o);
    let fim = if canhoto { Y_CANHOTO } else { Y_CANHOTO_FIM };
    let sn = &c["simples"];
    let alt_sn = match (
        sn["visivel"].as_bool().unwrap_or(false),
        sn["linha_tributos"].as_bool().unwrap_or(false),
    ) {
        (false, _) => 0.0,
        (true, false) => 22.22 - 21.57,
        (true, true) => 22.87 - 21.57,
    };
    // do federal ao inicio do texto das informacoes complementares
    let ate_compl = (18.32 - 17.02) + (21.57 - 18.99) + alt_sn + (22.27 - 20.90) + 0.41;
    // NT 008 v1.03, item 3.1: o Especial nao tem o bloco do ISSQN; no lugar entram imoveis, bens moveis e condominios.
    // Faltando pagina, cada lista mostra menos registros (sempre 1 ao menos) e a linha "(...)", e as informacoes
    // complementares ficam com 2 linhas no minimo.
    let mut alt = listas.alturas(o);
    while especial
        && municipal + alt.iter().sum::<f64>() + ate_compl + 2.0 * passo_compl() + FOLGA_INFO > fim
        && listas.encolher()
    {
        alt = listas.alturas(o);
    }
    let federal = if especial {
        municipal + alt.iter().sum::<f64>()
    } else {
        municipal
            + if c["municipal"]["visivel"].as_bool().unwrap_or(false) {
                2.59
            } else {
                0.32
            }
    };
    let ibscbs = federal + (18.32 - 17.02);
    let simples = ibscbs + (21.57 - 18.99);
    let totais = simples + alt_sn;
    let complementares = totais + (22.27 - 20.90);

    let desc = quebrar(s(&c["servico"]["descricao"]), T_VAL, larg_texto());
    let co = &c["complementares"];
    let compl = quebrar(s(&co["texto"]), T_COMPL, larg_texto());
    let mut n_desc = desc.len().max(1);
    let n_compl = compl.len().max(1);
    let reserva = n_compl.min(MIN_LINHAS_COMPL);
    let base = complementares + 0.41;
    let disp = (fim - base - FOLGA_INFO).max(0.0);
    let extra = (n_desc - 1) as f64 * passo_linha();
    let pedido = reserva as f64 * passo_compl();
    if extra + pedido > disp {
        let max_extra = (disp - pedido).max(0.0);
        n_desc = n_desc.min(1 + (max_extra / passo_linha() + 1e-9).floor() as usize);
    }
    n_desc = n_desc.max(1);
    let desloc = (n_desc - 1) as f64 * passo_linha();
    let topo_c = base + desloc;
    let n_c = (((fim - topo_c - FOLGA_INFO) / passo_compl() + 1e-9).floor() as i64).max(1) as usize;
    let mut l = json!({
        "tomador": r4(tomador), "destinatario": r4(destinatario), "intermediario": r4(intermediario),
        "servico": r4(servico), "municipal": r4(municipal), "federal": r4(federal), "ibscbs": r4(ibscbs),
        "servico_atividade": r4(atividade), "simples": r4(simples),
        "totais": r4(totais), "complementares": r4(complementares), "desloc": r4(desloc),
        "descricao": limitar(desc, n_desc, T_VAL, larg_texto()),
        "complementares_linhas": ajustar_compl(abreviar_inf_cont(co, compl, n_c), s(&co["linha_tributos"]), n_c),
    });
    if especial {
        l["objeto"] = json!({
            "imovel": r4(municipal), "bens": r4(municipal + alt[0]), "condominio": r4(municipal + alt[0] + alt[1]),
            "unidades": listas.n[0], "itens": listas.n[1], "cobrancas": listas.n[2], "descontos": listas.n[3],
        });
    }
    l
}
