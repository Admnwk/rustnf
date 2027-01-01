// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O detalhe de um pedido do assistente: a PREVIA que a aplicacao montou ao preparar o pedido (nada e' recalculado
//! aqui), em blocos de "rotulo: valor" na ordem em que quem usa quer ler, e as frases do dialogo de confirmacao e da
//! recusa. CPF e CNPJ aparecem como a aplicacao os guardou: mascarados.

use chrono::FixedOffset;
use rustnf_app::aguardando::Aguardando;
use serde_json::Value;

use super::agente_pedidos::{
    documento_da_acao, em_producao, emite_documento, horario, o_que_faz, quem_pediu, texto,
    valor_do_pedido, SituacaoDoPedido,
};
use super::mascara::decimal_para_dinheiro;

/// Um grupo de linhas "rotulo: valor" do detalhe.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bloco {
    /// O titulo do grupo.
    pub titulo: &'static str,
    /// As linhas.
    pub linhas: Vec<(String, String)>,
}

/// O detalhe de um pedido.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DetalheDoPedido {
    /// O id do pedido.
    pub id: String,
    /// O que ele faz.
    pub titulo: &'static str,
    /// A situacao.
    pub situacao: SituacaoDoPedido,
    /// Vale de verdade (producao)?
    pub producao: bool,
    /// O ambiente em destaque.
    pub ambiente: &'static str,
    /// O que a previa traz, em blocos.
    pub blocos: Vec<Bloco>,
    /// Os avisos da conferencia da nota (e o que os limites dizem).
    pub avisos: Vec<String>,
    /// Quem pediu e quando, ate quando vale, e o id.
    pub pedido: Vec<(String, String)>,
    /// O que aconteceu depois: quem decidiu, o motivo da recusa, o erro, o documento gerado.
    pub desfecho: Vec<(String, String)>,
}

/// O texto do ambiente em destaque.
#[must_use]
pub fn ambiente_em_destaque(producao: bool) -> &'static str {
    if producao {
        "Produção: vale de verdade"
    } else {
        "Produção restrita: é um teste, não vale como nota"
    }
}

fn par(rotulo: &str, valor: impl Into<String>) -> (String, String) {
    (rotulo.to_string(), valor.into())
}

/// Um valor do JSON como texto: texto, numero ou booleano; o resto, vazio.
fn como_texto(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        Value::Bool(b) => if *b { "sim" } else { "não" }.to_string(),
        _ => String::new(),
    }
}

fn dinheiro(v: &Value) -> String {
    let t = como_texto(v);
    if t.is_empty() {
        t
    } else {
        format!("R$ {}", decimal_para_dinheiro(&t))
    }
}

fn pessoa(v: &Value) -> Vec<(String, String)> {
    let mut l = Vec::new();
    let nome = texto(v, &["nome"]);
    if !nome.is_empty() {
        l.push(par("Nome", nome));
    }
    let doc = texto(v, &["documento"]);
    // "***" e' o que a aplicacao escreve quando nao ha documento legivel: nao ha o que mostrar
    if !doc.is_empty() && doc != "***" {
        l.push(par("Documento", doc));
    }
    l
}

const TOTAIS: [(&str, &str); 12] = [
    ("vProd", "Produtos"),
    ("vFrete", "Frete"),
    ("vSeg", "Seguro"),
    ("vDesc", "Desconto"),
    ("vOutro", "Outras despesas"),
    ("vBC", "Base do ICMS"),
    ("vICMS", "ICMS"),
    ("vST", "ICMS-ST"),
    ("vIPI", "IPI"),
    ("vPIS", "PIS"),
    ("vCOFINS", "COFINS"),
    ("vNF", "Total da nota"),
];

fn itens(previa: &Value) -> Vec<(String, String)> {
    previa["itens"]
        .as_array()
        .map(|l| {
            l.iter()
                .enumerate()
                .map(|(i, item)| {
                    let q = como_texto(&item["quantidade"]);
                    let vu = dinheiro(&item["valor_unitario"]);
                    let detalhe = match (q.is_empty(), vu.is_empty()) {
                        (false, false) => format!("{q} x {vu}"),
                        (false, true) => q,
                        (true, false) => vu,
                        (true, true) => String::new(),
                    };
                    (
                        format!("Item {}", i + 1),
                        format!("{} {detalhe}", texto(item, &["descricao"]))
                            .trim()
                            .to_string(),
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

fn valores_e_tributos(previa: &Value) -> Vec<Bloco> {
    let mut blocos = Vec::new();
    let mut valores = Vec::new();
    let total = dinheiro(&previa["valor_total"]);
    if !total.is_empty() {
        valores.push(par("Valor da nota", total));
    }
    for (chave, rotulo) in [
        ("desconto_incondicionado", "Desconto"),
        ("desconto_condicionado", "Desconto condicionado"),
    ] {
        let v = dinheiro(&previa["valores"][chave]);
        if !v.is_empty() {
            valores.push(par(rotulo, v));
        }
    }
    if !valores.is_empty() {
        blocos.push(Bloco {
            titulo: "Valores",
            linhas: valores,
        });
    }
    let mut tributos = Vec::new();
    let iss = &previa["tributos"]["iss"];
    if iss.is_object() {
        for (chave, rotulo) in [
            ("tributacao", "ISS: tributação"),
            ("retencao", "ISS: retenção"),
        ] {
            let t = como_texto(&iss[chave]);
            if !t.is_empty() {
                tributos.push(par(rotulo, t));
            }
        }
        let a = como_texto(&iss["aliquota_percentual"]);
        if !a.is_empty() {
            tributos.push(par("ISS: alíquota", format!("{} %", a.replace('.', ","))));
        }
    }
    let ibs = &previa["tributos"]["ibs_cbs"];
    if ibs.is_object() {
        for (chave, rotulo) in [
            ("cst", "IBS e CBS: situação"),
            ("classificacao", "IBS e CBS: classificação"),
            ("operacao", "IBS e CBS: operação"),
        ] {
            let t = como_texto(&ibs[chave]);
            if !t.is_empty() {
                tributos.push(par(rotulo, t));
            }
        }
    }
    // NF-e e NFC-e: os totais que a conferencia calculou
    if let Some(totais) = previa["tributos"].as_object().filter(|_| iss.is_null()) {
        for (chave, rotulo) in TOTAIS {
            if let Some(v) = totais.get(chave).filter(|v| !como_texto(v).is_empty()) {
                let com_tributos = (totais.get("vNFTot")).filter(|t| chave == "vNF" && *t != v);
                if let Some(t) = com_tributos {
                    tributos.push(par(
                        "Total sem o IBS, a CBS e o Imposto Seletivo",
                        dinheiro(v),
                    ));
                    tributos.push(par(rotulo, dinheiro(t)));
                } else {
                    tributos.push(par(rotulo, dinheiro(v)));
                }
            }
        }
    }
    if !tributos.is_empty() {
        blocos.push(Bloco {
            titulo: "Tributos que a conferência calculou",
            linhas: tributos,
        });
    }
    blocos
}

fn do_pedido_simples(previa: &Value) -> Vec<(String, String)> {
    let mut l = Vec::new();
    for (chave, rotulo) in [
        ("chave", "Chave de acesso"),
        ("tipo", "Tipo"),
        ("motivo", "Motivo"),
        ("justificativa", "Justificativa"),
        ("texto", "Texto da correção"),
        ("serie", "Série"),
        ("inicio", "Primeiro número"),
        ("fim", "Último número"),
        ("ciencia", "Dar ciência da operação"),
    ] {
        let t = como_texto(&previa[chave]);
        let t = if chave == "chave" {
            super::chave::em_grupos(&t)
        } else if chave == "tipo" && !t.is_empty() {
            tipo_em_palavras(&t)
        } else {
            t
        };
        if !t.is_empty() {
            l.push(par(rotulo, t));
        }
    }
    l
}

fn avisos(previa: &Value) -> Vec<String> {
    let mut v = Vec::new();
    if let Some(l) = previa["avisos"].as_array() {
        for a in l {
            let t = match a {
                Value::String(s) => s.clone(),
                Value::Object(_) => texto(a, &["mensagem"]).to_string(),
                _ => String::new(),
            };
            if !t.is_empty() {
                v.push(t);
            }
        }
    }
    v
}

fn limites(previa: &Value) -> Option<Bloco> {
    let l = previa.get("limites").filter(|l| l.is_object())?;
    let mut linhas = Vec::new();
    for (chave, rotulo) in [
        ("ja_saiu_hoje", "Já saiu hoje"),
        ("notas_hoje", "Notas de hoje"),
        ("depois_desta_nota", "Depois desta nota"),
        ("aviso", "Aviso"),
    ] {
        let t = como_texto(&l[chave]);
        if !t.is_empty() {
            linhas.push(par(rotulo, t));
        }
    }
    (!linhas.is_empty()).then_some(Bloco {
        titulo: "Limites",
        linhas,
    })
}

impl DetalheDoPedido {
    /// O detalhe do pedido guardado.
    #[must_use]
    pub fn de(a: &Aguardando, fuso: FixedOffset) -> Self {
        let p = &a.previa;
        let mut blocos = Vec::new();
        for (titulo, v) in [("Quem emite", &p["emitente"]), ("Cliente", &p["cliente"])] {
            let linhas = pessoa(v);
            if !linhas.is_empty() {
                blocos.push(Bloco { titulo, linhas });
            }
        }
        if p["servico"].is_object() {
            let mut linhas = vec![par("Descrição", texto(p, &["servico", "descricao"]))];
            let codigo = texto(p, &["servico", "codigo_tributacao_nacional"]);
            if !codigo.is_empty() {
                linhas.push(par("Código de tributação", codigo));
            }
            blocos.push(Bloco {
                titulo: "Serviço",
                linhas,
            });
        }
        let linhas = itens(p);
        if !linhas.is_empty() {
            blocos.push(Bloco {
                titulo: "Itens",
                linhas,
            });
        }
        let linhas = do_pedido_simples(p);
        if !linhas.is_empty() {
            blocos.push(Bloco {
                titulo: "O que será feito",
                linhas,
            });
        }
        blocos.extend(valores_e_tributos(p));
        blocos.extend(limites(p));
        let producao = em_producao(a);
        let mut pedido = vec![
            par("Pedido", a.id.clone()),
            par("Quem pediu", quem_pediu(a)),
            par("Pedido em", horario(&a.criado_em, fuso)),
            par("Vale até", horario(&a.valido_ate, fuso)),
        ];
        if a.estado == rustnf_app::aguardando::Estado::Aguardando {
            pedido.push(par("Perfil do pedido", a.pediu.perfil.clone()));
        }
        Self {
            id: a.id.clone(),
            titulo: o_que_faz(&a.acao),
            situacao: SituacaoDoPedido::de(a.estado),
            producao,
            ambiente: ambiente_em_destaque(producao),
            blocos,
            avisos: avisos(p),
            pedido,
            desfecho: desfecho(a, fuso),
        }
    }
}

fn desfecho(a: &Aguardando, fuso: FixedOffset) -> Vec<(String, String)> {
    let mut l = Vec::new();
    if let Some(quem) = &a.decidido_por {
        let nome = if quem.is_empty() {
            "sem nome informado".to_string()
        } else {
            format!("{quem} (declarado)")
        };
        let quando = a
            .decidido_em
            .as_deref()
            .map(|t| format!(", em {}", horario(t, fuso)))
            .unwrap_or_default();
        l.push(par("Decidido por", format!("{nome}{quando}")));
    }
    if let Some(m) = &a.motivo {
        l.push(par("Motivo da recusa", m.clone()));
    }
    if let Some(e) = &a.erro {
        l.push(par("O que deu errado", e.clone()));
    }
    if let Some(d) = &a.documento {
        l.push(par("Documento", d.clone()));
    }
    l
}

/// A frase do dialogo de confirmacao: diz em uma linha o que vai acontecer, com o ambiente.
#[must_use]
pub fn frase_da_confirmacao(a: &Aguardando) -> String {
    let producao = em_producao(a);
    let onde = if producao {
        "em PRODUÇÃO: vale de verdade"
    } else {
        "em produção restrita: é um teste e não vale como nota"
    };
    let doc = documento_da_acao(&a.acao);
    let p = &a.previa;
    if emite_documento(&a.acao) {
        let valor = valor_do_pedido(a).map_or_else(String::new, |v| format!(" de {v}"));
        let nome = texto(p, &["cliente", "nome"]);
        let para = if nome.is_empty() {
            String::new()
        } else {
            let d = texto(p, &["cliente", "documento"]);
            let rotulo = if d.contains('/') { "CNPJ" } else { "CPF" };
            if d.is_empty() || d == "***" {
                format!(" para {nome}")
            } else {
                format!(" para {nome} ({rotulo} {d})")
            }
        };
        return format!("Emitir a {doc}{valor}{para} {onde}.");
    }
    let chave = texto(p, &["chave"]);
    let sobre = if chave.is_empty() {
        String::new()
    } else {
        // inteira: cortada, sumiam o CNPJ e o numero, justamente o que diz de qual nota se trata
        format!(" (chave {})", super::chave::em_grupos(chave))
    };
    let como = match texto(p, &["tipo"]) {
        "" => String::new(),
        t => format!(": {}", tipo_em_palavras(t)),
    };
    let faixa = if a.acao == "inutilizar_nfe" {
        let (serie, inicio, fim) = (
            como_texto(&p["serie"]),
            como_texto(&p["inicio"]),
            como_texto(&p["fim"]),
        );
        let ate = if fim.is_empty() || fim == inicio {
            format!(", número {inicio}")
        } else {
            format!(", números {inicio} a {fim}")
        };
        format!(", série {serie}{ate}")
    } else {
        String::new()
    };
    format!("{}{como}{faixa}{sobre} {onde}.", o_que_faz(&a.acao))
}

/// O tipo do evento (`nao_realizada`) nas palavras de quem confirma.
fn tipo_em_palavras(tipo: &str) -> String {
    match tipo {
        "ciencia" => "ciência da operação".into(),
        "confirmacao" => "CONFIRMAÇÃO da operação".into(),
        "desconhecimento" => "DESCONHECIMENTO da operação".into(),
        "nao_realizada" => "OPERAÇÃO NÃO REALIZADA".into(),
        outro => outro.replace('_', " "),
    }
}

/// O texto do dialogo da segunda confirmacao, quando o pedido passa do limite configurado.
#[must_use]
pub fn frase_do_acima_do_limite(motivo_do_limite: &str) -> String {
    format!(
        "{motivo_do_limite}. Se você confirmar mesmo assim, a nota sai acima do limite que você configurou e isso fica registrado, com o seu nome."
    )
}

#[cfg(test)]
mod testes;
