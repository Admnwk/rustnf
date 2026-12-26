// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O registro (trilha) de quem pediu o que, na janela: as linhas de um mes, da mais nova para a mais antiga, em
//! palavras. So' leitura. O arquivo nunca guarda CPF ou CNPJ inteiro, e nada aqui o "desmascara". A aplicacao grava duas
//! linhas por acao (a intencao e o desfecho): a lista mostra o desfecho e, so' quando ele nao chegou a ser gravado, a
//! intencao.

use chrono::FixedOffset;
use serde_json::Value;

use super::agente_pedidos::{encurtar_chave, horario_com_segundos, o_que_faz, texto};
use super::certificado::Gravidade;
use super::mascara::frase;

/// Uma linha do registro.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinhaDoRegistro {
    /// Quando (hora local).
    pub quando: String,
    /// Por onde chegou o pedido.
    pub por_onde: String,
    /// Quem pediu, como DECLARADO (ninguem confere).
    pub quem: String,
    /// O que se pediu.
    pub o_que: String,
    /// Sobre o que (pedido, nota); vazio se nao ha.
    pub alvo: String,
    /// O valor, `R$ 150,00`; vazio se nao ha.
    pub valor: String,
    /// Como terminou, em palavras.
    pub resultado: String,
    /// A cor do resultado.
    pub gravidade: Gravidade,
}

/// Por onde o pedido chegou, em palavras.
#[must_use]
pub fn por_onde(face: &str, transporte: &str, perfil: &str) -> String {
    match (face, transporte) {
        ("cli", _) => "Linha de comando".into(),
        ("janela", _) => "Programa para Windows".into(),
        ("http", _) => format!("API (perfil {perfil})"),
        ("mcp", "stdio") => "Assistente por MCP local".into(),
        ("mcp", "http") => "Assistente por MCP em rede".into(),
        ("mcp", _) => "Assistente por MCP".into(),
        (outra, _) => format!("Outro canal ({outra})"),
    }
}

/// O que a acao do registro quer dizer, em palavras.
#[must_use]
pub fn acao_em_palavras(acao: &str) -> String {
    match acao {
        "confirmar_aguardando" => "Confirmar pedido".into(),
        "recusar_aguardando" => "Recusar pedido".into(),
        "expirar_aguardando" => "Pedido expirou".into(),
        "acima_do_limite" => "Confirmado acima do limite".into(),
        outra => {
            let conhecida = o_que_faz(outra);
            if conhecida == "Pedido do assistente" {
                frase(&outra.replace('_', " "))
            } else {
                conhecida.into()
            }
        }
    }
}

fn alvo_em_palavras(alvo: &str) -> String {
    let id_de_pedido = alvo.len() == 16 && alvo.bytes().all(|b| b.is_ascii_hexdigit());
    if id_de_pedido {
        format!("Pedido {alvo}")
    } else {
        encurtar_chave(alvo)
    }
}

fn resultado_em_palavras(resultado: &str, codigo: &str) -> (String, Gravidade) {
    match (resultado, codigo) {
        ("ok", "expirado") => ("Expirou".into(), Gravidade::Neutro),
        ("ok", _) => ("Feito".into(), Gravidade::Ok),
        ("recusado", "limite") => ("Recusado: acima do limite".into(), Gravidade::Aviso),
        ("recusado", "perfil") => ("Recusado: sem permissão".into(), Gravidade::Aviso),
        ("recusado", _) => ("Recusado".into(), Gravidade::Aviso),
        ("erro", "sefin") => ("Sem resposta da Sefin ou da SEFAZ".into(), Gravidade::Erro),
        ("erro", _) => ("Deu erro".into(), Gravidade::Erro),
        _ => ("Sem desfecho gravado".into(), Gravidade::Neutro),
    }
}

fn linha(v: &Value, fuso: FixedOffset) -> LinhaDoRegistro {
    let nome = texto(v, &["solicitante", "nome"]);
    let valor = texto(v, &["valor"]);
    // a marca do limite so' tem a linha da intencao: ela e' o proprio fato
    let (resultado, gravidade) = if texto(v, &["acao"]) == "acima_do_limite" {
        ("Registrado".to_string(), Gravidade::Aviso)
    } else {
        resultado_em_palavras(texto(v, &["resultado"]), texto(v, &["codigo"]))
    };
    LinhaDoRegistro {
        quando: horario_com_segundos(texto(v, &["quando"]), fuso),
        por_onde: por_onde(
            texto(v, &["face"]),
            texto(v, &["transporte"]),
            texto(v, &["perfil"]),
        ),
        quem: if nome.is_empty() {
            "Sem nome informado".into()
        } else {
            format!("{nome} (declarado)")
        },
        o_que: acao_em_palavras(texto(v, &["acao"])),
        alvo: alvo_em_palavras(texto(v, &["alvo"])),
        valor: if valor.is_empty() {
            String::new()
        } else {
            format!("R$ {valor}")
        },
        resultado,
        gravidade,
    }
}

/// As linhas do mes, da mais nova para a mais antiga. `linhas` vem da trilha, da mais antiga para a mais nova.
#[must_use]
pub fn linhas_do_registro(linhas: &[Value], fuso: FixedOffset) -> Vec<LinhaDoRegistro> {
    let mut saida: Vec<(usize, LinhaDoRegistro)> = Vec::new();
    // as intencoes que ainda esperam o desfecho, pelo indice em `saida`
    let mut esperando: Vec<(usize, &Value)> = Vec::new();
    for v in linhas {
        let fase = texto(v, &["fase"]);
        if fase == "pedido" {
            esperando.push((saida.len(), v));
            saida.push((saida.len(), linha(v, fuso)));
            continue;
        }
        let mesma = |p: &Value| {
            ["acao", "face", "perfil"]
                .iter()
                .all(|k| texto(p, &[k]) == texto(v, &[k]))
                && texto(p, &["solicitante", "nome"]) == texto(v, &["solicitante", "nome"])
        };
        if let Some(pos) = esperando.iter().rposition(|(_, p)| mesma(p)) {
            let (i, _) = esperando.remove(pos);
            saida[i].1 = linha(v, fuso);
        } else {
            saida.push((saida.len(), linha(v, fuso)));
        }
    }
    saida.into_iter().rev().map(|(_, l)| l).collect()
}

/// O mes `AAAA-MM` como a tela o escreve: `novembro de 2026`.
#[must_use]
pub fn mes_por_extenso(mes: &str) -> String {
    const NOMES: [&str; 12] = [
        "janeiro",
        "fevereiro",
        "março",
        "abril",
        "maio",
        "junho",
        "julho",
        "agosto",
        "setembro",
        "outubro",
        "novembro",
        "dezembro",
    ];
    let (ano, m) = mes.split_once('-').unwrap_or((mes, ""));
    match m
        .parse::<usize>()
        .ok()
        .and_then(|n| NOMES.get(n.wrapping_sub(1)))
    {
        Some(nome) => format!("{nome} de {ano}"),
        None => mes.to_string(),
    }
}

#[cfg(test)]
mod testes {
    use serde_json::json;

    use super::*;

    fn fuso() -> FixedOffset {
        FixedOffset::west_opt(3 * 3600).unwrap()
    }

    fn l(fase: &str, acao: &str, resultado: Option<(&str, &str)>) -> Value {
        let mut v = json!({
            "quando": "2026-11-30T15:04:05Z", "fase": fase, "face": "mcp", "perfil": "preparar",
            "solicitante": {"nome": "assistente", "declarado": true}, "acao": acao, "alvo": "0123456789abcdef",
            "valor": "150,00", "transporte": "stdio"
        });
        if let Some((r, c)) = resultado {
            v["resultado"] = json!(r);
            v["codigo"] = json!(c);
        }
        v
    }

    #[test]
    fn mostra_o_desfecho_e_nao_a_intencao_do_mesmo_pedido() {
        let linhas = vec![
            l("pedido", "emitir_nfse", None),
            l("resultado", "emitir_nfse", Some(("ok", ""))),
        ];
        let r = linhas_do_registro(&linhas, fuso());
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].resultado, "Feito");
        assert_eq!(r[0].por_onde, "Assistente por MCP local");
        assert_eq!(r[0].quem, "assistente (declarado)");
        assert_eq!(r[0].quando, "30/11 12:04:05");
        assert_eq!(r[0].valor, "R$ 150,00");
        assert_eq!(r[0].alvo, "Pedido 0123456789abcdef");
    }

    #[test]
    fn a_mais_nova_vem_primeiro_e_a_intencao_sem_desfecho_aparece() {
        let linhas = vec![
            l("pedido", "emitir_nfse", None),
            l("resultado", "emitir_nfse", Some(("recusado", "limite"))),
            l("pedido", "cancelar_nfe", None),
        ];
        let r = linhas_do_registro(&linhas, fuso());
        assert_eq!(r.len(), 2);
        assert_eq!(r[0].o_que, "Cancelar NF-e");
        assert_eq!(r[0].resultado, "Sem desfecho gravado");
        assert_eq!(r[1].resultado, "Recusado: acima do limite");
    }

    #[test]
    fn linha_de_outro_tempo_e_de_outra_face_continuam_legiveis() {
        // uma linha gravada antes de existir o campo `transporte` e a face `janela`
        let antiga = json!({
            "quando": "2026-10-01T12:00:00Z", "fase": "resultado", "face": "cli", "perfil": "local",
            "solicitante": {"nome": "", "declarado": true}, "acao": "gravar_cliente", "resultado": "ok"
        });
        let nova = json!({
            "quando": "2026-12-01T12:00:00Z", "fase": "resultado", "face": "janela", "perfil": "local",
            "solicitante": {"nome": "maria", "declarado": true}, "acao": "confirmar_aguardando", "resultado": "ok"
        });
        let r = linhas_do_registro(&[antiga, nova], fuso());
        assert_eq!(r[0].por_onde, "Programa para Windows");
        assert_eq!(r[0].o_que, "Confirmar pedido");
        assert_eq!(r[1].por_onde, "Linha de comando");
        assert_eq!(r[1].o_que, "Gravar cliente");
        assert_eq!(r[1].quem, "Sem nome informado");
    }

    #[test]
    fn o_mes_por_extenso() {
        assert_eq!(mes_por_extenso("2026-11"), "novembro de 2026");
        assert_eq!(mes_por_extenso("2026-13"), "2026-13");
    }
}
