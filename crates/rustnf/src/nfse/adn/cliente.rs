// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A distribuicao no cliente: `distribuir`, `sincronizar` e `sincronizar_gravando`.
//!
//! A regra do cursor esta no `//!` do modulo (`nfse::adn`): descarta NSU menor ou igual ao `ult_nsu`, so' anda para o
//! maior NSU recebido, nunca volta, fecha buraco por `lote=false` e espera uma hora depois do "nenhum documento".

use crate::texto::quantas;
use chrono::{DateTime, FixedOffset, NaiveDate, Offset, Utc};
use serde_json::Value;

use super::super::leitura::{mensagens, Mensagem};
use super::super::sefin::{ClienteNfse, Transporte};
use super::cursor::{CursorAdn, FaixaNsuAdn, ESPERA};
use super::documento::{abrir_doc, DocAdn};
use super::resposta::{self, Corpo};
use super::resultado::{DesfechoAdn, PrimeiroNsuAdn, ResultadoAdn};

/// A faixa de NSU que falta e e' maior que isto nao entra no cursor: um salto grande nao e' uma falha de entrega que se
/// conserte buscando um a um. Vai em [`ResultadoAdn::irrecuperaveis`]. Prudencia da biblioteca; a norma nao fixa o numero.
pub const LACUNA_MAXIMA: u64 = 500;

/// Quantos NSU em lacuna `sincronizar` busca por chamada (o resto fica no cursor para a rodada seguinte).
pub const LACUNAS_POR_RODADA: usize = 50;

/// As faixas de NSU que faltam entre o que o cursor ja cobria e os documentos do lote (em ordem e sem repeticao): as que
/// cabem no cursor e as grandes demais.
fn lacunas_do_lote(anterior: u64, nsus: &[u64]) -> (Vec<FaixaNsuAdn>, Vec<FaixaNsuAdn>) {
    let mut faixas = Vec::new();
    // o primeiro lote nao cobra o que vem antes do primeiro documento
    let mut esperado = (anterior != 0).then(|| anterior + 1);
    for &n in nsus {
        if let Some(e) = esperado.filter(|e| n > *e) {
            faixas.push(FaixaNsuAdn {
                inicio: e,
                fim: n - 1,
            });
        }
        esperado = Some(n.saturating_add(1));
    }
    faixas
        .into_iter()
        .partition(|f| f.tamanho() <= LACUNA_MAXIMA)
}

/// Separa o que e' novo do que o cursor ja cobria: NSU menor ou igual ao `ult_nsu` (a API pode entregar a partir do
/// proprio NSU pedido) e NSU repetido no mesmo lote ficam fora. Devolve (novos em ordem de NSU, repetidos).
fn separar(ult_nsu: u64, mut docs: Vec<DocAdn>) -> (Vec<DocAdn>, Vec<u64>) {
    docs.sort_by_key(|d| d.nsu);
    let mut novos: Vec<DocAdn> = Vec::with_capacity(docs.len());
    let mut repetidos = Vec::new();
    for d in docs {
        if d.nsu <= ult_nsu || novos.last().is_some_and(|u| u.nsu == d.nsu) {
            repetidos.push(d.nsu);
        } else {
            novos.push(d);
        }
    }
    (novos, repetidos)
}

/// A hora de Brasilia (`HH:MM`) de um instante: a frase e' para quem trabalha no horario do pais.
fn hora_de_brasilia(t: DateTime<Utc>) -> String {
    let fuso = FixedOffset::west_opt(3 * 3600).unwrap_or_else(|| Utc.fix());
    t.with_timezone(&fuso).format("%H:%M").to_string()
}

fn juntar(m: &[Mensagem]) -> String {
    m.iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join("; ")
}

impl<T: Transporte> ClienteNfse<T> {
    /// O CNPJ (ou, na falta, o CPF) do titular do certificado: a quem pertence a distribuicao e o papel nas notas.
    fn titular(&self) -> &str {
        if self.certificado.cnpj.is_empty() {
            &self.certificado.cpf
        } else {
            &self.certificado.cnpj
        }
    }

    /// UMA chamada: `GET {adn}/DFe/{nsu}?cnpjConsulta={titular}&lote={lote}` (`cpfConsulta` se o titular e' CPF). O
    /// documento consultado e' SEMPRE o do proprio titular do certificado: sem o parametro o ADN da producao restrita
    /// recusa a consulta (`REJEICAO` sem codigo), embora o Manual dos Contribuintes diga que ele e' opcional. Le o corpo em
    /// 200, 400 e 404 e decide pelo `StatusProcessamento`, nao pelo codigo HTTP. Sem cursor: devolve o lote como a API o
    /// mandou (sem descartar NSU nem anotar espera); quem quer a regra do cursor usa `sincronizar`.
    ///
    /// `lote = true`: ate um lote de DF-e a partir do NSU; `lote = false`: so' o documento do NSU (para lacuna ou para reler
    /// um documento cru).
    pub async fn distribuir(&self, nsu: u64, lote: bool) -> ResultadoAdn {
        let titular = self.titular();
        let parametro = if titular.len() == 11 {
            "cpfConsulta"
        } else {
            "cnpjConsulta"
        };
        let url = format!("{}/DFe/{nsu}?{parametro}={titular}&lote={lote}", self.adn);
        let (st, _, corpo, rede) = self.chamar("GET", &url, None, "application/json").await;
        let mut r = self.desfecho_da_resposta(st, corpo.as_ref(), resposta::ler);
        r.http = st;
        if !rede.is_empty() {
            r.detalhe = rede;
        }
        r
    }

    /// UMA chamada: `GET {adn}/DFe/PrimeiroNSU/{data}`, o primeiro NSU que o ADN gerou para o titular do certificado
    /// na data (a data de GERACAO do NSU, quando o documento ficou disponivel para distribuicao; quase sempre a da
    /// emissao, mas nao garantido: a nota enviada com atraso cai no dia em que chegou). Serve para comecar a
    /// distribuicao numa data em vez de baixar o historico inteiro: o cursor recebe `nsu - 1`, porque `GET /DFe/{NSU}`
    /// entrega a partir do NSU seguinte ao pedido.
    ///
    /// A rota nao tem `cnpjConsulta` nem `cpfConsulta` (Swagger dos contribuintes, producao e producao restrita, lido em
    /// 09/12/2026): o titular e' o do certificado. Le o corpo em 200, 400 e 404 e decide pelo `StatusProcessamento`:
    /// `DOCUMENTOS_LOCALIZADOS` com o `PrimeiroNSU` vira `Localizados` e `nsu`; `NENHUM_DOCUMENTO_LOCALIZADO`,
    /// `NenhumDocumento` (nenhum documento gerado nessa data); a recusa e a falha, como em `distribuir`. Nao mexe em
    /// cursor nenhum.
    pub async fn primeiro_nsu(&self, data: NaiveDate) -> PrimeiroNsuAdn {
        let url = format!("{}/DFe/PrimeiroNSU/{}", self.adn, data.format("%Y-%m-%d"));
        let (st, _, corpo, rede) = self.chamar("GET", &url, None, "application/json").await;
        let mut r = self.desfecho_da_resposta(st, corpo.as_ref(), resposta::ler_primeiro);
        r.http = st;
        if !rede.is_empty() {
            r.detalhe = rede;
        }
        let dia = data.format("%d/%m/%Y");
        let nsu = match (&r.desfecho, corpo.as_ref().map(resposta::ler_primeiro)) {
            (
                DesfechoAdn::Localizados,
                Some(resposta::Resposta {
                    corpo: Corpo::Primeiro(n),
                    ..
                }),
            ) => {
                r.frase = format!("O primeiro documento gerado em {dia} tem o NSU {n}.");
                Some(n)
            }
            (DesfechoAdn::NenhumDocumento { .. }, _) => {
                r.frase = format!(
                    "Nenhum documento foi gerado para o titular do certificado em {dia}: escolha outro dia."
                );
                None
            }
            _ => None,
        };
        PrimeiroNsuAdn { nsu, resultado: r }
    }

    fn desfecho_da_resposta(
        &self,
        st: u16,
        corpo: Option<&Value>,
        ler: fn(&Value) -> resposta::Resposta,
    ) -> ResultadoAdn {
        let sem_resposta = |detalhe: String| {
            let mut r = ResultadoAdn::novo(
                DesfechoAdn::Indisponivel,
                "O ADN nao respondeu agora: nada foi gravado, tente de novo mais tarde.",
            );
            r.detalhe = detalhe;
            r
        };
        // 5xx e 429 nao dizem nada sobre os documentos, mesmo com corpo no esquema
        let Some(corpo) = corpo.filter(|_| st != 0 && st < 500 && st != 429) else {
            let mut r = sem_resposta(format!("HTTP {st}"));
            r.erros = corpo.map(mensagens).unwrap_or_default().0;
            return r;
        };
        let lida = ler(corpo);
        let motivo = juntar(&lida.erros);
        let codigo = lida
            .erros
            .first()
            .map(|e| e.codigo.trim().to_string())
            .unwrap_or_default();
        let mut r = match lida.corpo {
            Corpo::Localizados(itens) => {
                let titular = self.titular();
                let mut docs: Vec<DocAdn> =
                    itens.into_iter().map(|i| abrir_doc(i, titular)).collect();
                docs.sort_by_key(|d| d.nsu);
                let n = docs.len();
                let mut r = ResultadoAdn::novo(
                    DesfechoAdn::Localizados,
                    format!(
                        "{}.",
                        quantas(n, "documento localizado", "documentos localizados")
                    ),
                );
                r.documentos = docs;
                r
            }
            Corpo::Nenhum { codigo } => ResultadoAdn::novo(
                DesfechoAdn::NenhumDocumento { codigo },
                "Nenhum documento localizado.",
            ),
            Corpo::Certificado => ResultadoAdn::novo(
                DesfechoAdn::Certificado {
                    codigo,
                    motivo: motivo.clone(),
                },
                format!("O ADN recusou o certificado de transmissao: {motivo}"),
            ),
            Corpo::Rejeitada => ResultadoAdn::novo(
                DesfechoAdn::Rejeitada {
                    codigo,
                    motivo: motivo.clone(),
                },
                if motivo.is_empty() {
                    "O ADN recusou a consulta.".to_string()
                } else {
                    format!("O ADN recusou a consulta: {motivo}")
                },
            ),
            Corpo::Primeiro(n) => ResultadoAdn::novo(
                DesfechoAdn::Localizados,
                format!("Primeiro NSU da data: {n}."),
            ),
            Corpo::Ilegivel(m) => sem_resposta(m),
        };
        r.erros = lida.erros;
        r.alertas = lida.alertas;
        r.tipo_consulta = lida.tipo_consulta;
        r
    }

    /// Le a fila do titular a partir do cursor, lote a lote, parando no "nenhum documento" (grava a espera de uma hora no
    /// cursor), na rejeicao, na falha ou em `max_lotes` (no minimo um), e fecha as lacunas por `lote=false`. Antes do
    /// `espera_ate` do cursor NAO chama a rede: o desfecho diz ate quando aguardar.
    ///
    /// O cursor (`&mut`) e' atualizado a cada lote. Quem precisa gravar os documentos e o cursor juntos, lote a lote, usa
    /// [`ClienteNfse::sincronizar_gravando`]; aqui os documentos so' chegam no fim, e um corte no meio perde os do que ja
    /// passou pelo cursor.
    pub async fn sincronizar(&self, cursor: &mut CursorAdn, max_lotes: usize) -> ResultadoAdn {
        let sem_gravar = &mut |_: &[DocAdn], _: &CursorAdn| Ok::<(), std::convert::Infallible>(());
        match self.sincronizar_com(cursor, max_lotes, sem_gravar).await {
            Ok(r) => r,
            Err(nunca) => match nunca {},
        }
    }

    /// Como [`ClienteNfse::sincronizar`], mas a CADA lote (e a cada lacuna fechada) chama `gravar(documentos, cursor_novo)`:
    /// grave os dois na MESMA transacao. O cursor `&mut` so' recebe o lote depois que o `gravar` deu certo; erro em
    /// `gravar` para o laco SEM avancar o cursor desse lote (os documentos dele voltam na proxima chamada). O "nenhum
    /// documento" tambem passa por `gravar` (sem documentos), para a espera ficar gravada.
    ///
    /// # Errors
    ///
    /// O erro do `gravar`.
    pub async fn sincronizar_gravando<E>(
        &self,
        cursor: &mut CursorAdn,
        max_lotes: usize,
        mut gravar: impl FnMut(&[DocAdn], &CursorAdn) -> Result<(), E>,
    ) -> Result<ResultadoAdn, E> {
        self.sincronizar_com(cursor, max_lotes, &mut gravar).await
    }

    async fn sincronizar_com<E>(
        &self,
        cursor: &mut CursorAdn,
        max_lotes: usize,
        gravar: &mut impl FnMut(&[DocAdn], &CursorAdn) -> Result<(), E>,
    ) -> Result<ResultadoAdn, E> {
        let agora = (self.relogio)();
        if let Some(ate) = cursor.aguardar_ate(agora) {
            return Ok(ResultadoAdn::novo(
                DesfechoAdn::Aguarde { ate },
                format!(
                    "Aguarde ate {} (horario de Brasilia) para pedir a distribuicao de novo: nao havia documento novo e o \
                     ADN manda esperar uma hora. Nada foi enviado.",
                    hora_de_brasilia(ate)
                ),
            ));
        }
        let mut todos: Vec<DocAdn> = Vec::new();
        let mut repetidos: Vec<u64> = Vec::new();
        let mut irrecuperaveis: Vec<FaixaNsuAdn> = Vec::new();
        let mut lotes = 0;
        let mut ultimo = loop {
            let mut r = self.distribuir(cursor.ult_nsu, true).await;
            if r.desfecho == DesfechoAdn::Localizados {
                let (novos, rep) = separar(cursor.ult_nsu, std::mem::take(&mut r.documentos));
                repetidos.extend(rep);
                if novos.is_empty() {
                    // so' o que o cursor ja cobria (API que entrega a partir do proprio NSU): a fila esta em dia
                    r.desfecho = DesfechoAdn::NenhumDocumento {
                        codigo: String::new(),
                    };
                    r.detalhe = "o lote so' trouxe NSU ja entregues".into();
                } else {
                    let nsus: Vec<u64> = novos.iter().map(|d| d.nsu).collect();
                    let (faixas, grandes) = lacunas_do_lote(cursor.ult_nsu, &nsus);
                    let mut novo = cursor.clone();
                    novo.ult_nsu = nsus
                        .last()
                        .copied()
                        .unwrap_or(novo.ult_nsu)
                        .max(novo.ult_nsu);
                    novo.espera_ate = None;
                    novo.somar_lacunas(faixas);
                    gravar(&novos, &novo)?;
                    *cursor = novo;
                    irrecuperaveis.extend(grandes);
                    lotes += 1;
                    todos.extend(novos);
                    if lotes >= max_lotes.max(1) {
                        r.ha_mais = true;
                        break r;
                    }
                    continue;
                }
            }
            if matches!(r.desfecho, DesfechoAdn::NenhumDocumento { .. }) {
                let mut novo = cursor.clone();
                novo.espera_ate = Some(agora + ESPERA);
                gravar(&[], &novo)?;
                *cursor = novo;
            }
            break r;
        };
        if ultimo.ok() || ultimo.ha_mais {
            self.fechar_lacunas(cursor, &mut todos, gravar, &mut ultimo)
                .await?;
        }
        ultimo.frase = frase_final(&ultimo, todos.len(), lotes, agora);
        ultimo.lotes = lotes;
        ultimo.documentos = todos;
        ultimo.repetidos = repetidos;
        ultimo.irrecuperaveis = irrecuperaveis;
        Ok(ultimo)
    }

    /// Busca por `lote=false` as lacunas do cursor (ate [`LACUNAS_POR_RODADA`] por chamada de `sincronizar`). O que a API
    /// diz que nao existe (E2230) sai da lista; falha para onde esta e deixa o motivo no `detalhe`.
    async fn fechar_lacunas<E>(
        &self,
        cursor: &mut CursorAdn,
        todos: &mut Vec<DocAdn>,
        gravar: &mut impl FnMut(&[DocAdn], &CursorAdn) -> Result<(), E>,
        r: &mut ResultadoAdn,
    ) -> Result<(), E> {
        let mut buscadas = 0;
        while let Some(nsu) = cursor.proxima_lacuna() {
            if buscadas >= LACUNAS_POR_RODADA {
                r.detalhe = format!("{LACUNAS_POR_RODADA} NSU em lacuna buscados nesta rodada; o resto fica no cursor");
                return Ok(());
            }
            buscadas += 1;
            let p = self.distribuir(nsu, false).await;
            let docs: Vec<DocAdn> = match p.desfecho {
                DesfechoAdn::Localizados => {
                    let so_o_pedido: Vec<DocAdn> =
                        p.documentos.into_iter().filter(|d| d.nsu == nsu).collect();
                    if so_o_pedido.is_empty() {
                        r.detalhe = format!("lacuna {nsu}: a resposta nao trouxe o NSU pedido");
                        return Ok(());
                    }
                    so_o_pedido
                }
                DesfechoAdn::NenhumDocumento { .. } => Vec::new(),
                _ => {
                    r.detalhe = format!("lacuna {nsu}: {}", p.frase);
                    return Ok(());
                }
            };
            let mut novo = cursor.clone();
            novo.resolver(nsu);
            gravar(&docs, &novo)?;
            *cursor = novo;
            todos.extend(docs);
        }
        Ok(())
    }
}

fn frase_final(r: &ResultadoAdn, documentos: usize, lotes: usize, agora: DateTime<Utc>) -> String {
    match &r.desfecho {
        DesfechoAdn::NenhumDocumento { .. } => format!(
            "{} em {}; a fila esta em dia. Peca de novo so' depois das {} (horario de Brasilia): o ADN manda esperar \
             uma hora.",
            quantas(documentos, "documento novo", "documentos novos"),
            quantas(lotes, "lote", "lotes"),
            hora_de_brasilia(agora + ESPERA)
        ),
        DesfechoAdn::Localizados if r.ha_mais => format!(
            "{} em {}; ha mais na fila (proxima rodada).",
            quantas(documentos, "documento", "documentos"),
            quantas(lotes, "lote", "lotes")
        ),
        _ if documentos > 0 => format!(
            "{} em {} ja entregues; depois disso: {}",
            quantas(documentos, "documento novo", "documentos novos"),
            quantas(lotes, "lote", "lotes"),
            r.frase
        ),
        _ => r.frase.clone(),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod testes {
    use super::*;

    fn faixa(a: u64, b: u64) -> FaixaNsuAdn {
        FaixaNsuAdn { inicio: a, fim: b }
    }

    #[test]
    fn lacuna_no_meio_do_lote_e_antes_do_primeiro_quando_o_cursor_ja_andou() {
        let (f, grandes) = lacunas_do_lote(10, &[12, 13, 16]);
        assert_eq!(f, vec![faixa(11, 11), faixa(14, 15)]);
        assert!(grandes.is_empty());
    }

    #[test]
    fn primeiro_lote_nao_cobra_o_que_vem_antes_do_primeiro_documento() {
        assert!(lacunas_do_lote(0, &[500, 501]).0.is_empty());
        assert!(lacunas_do_lote(7, &[8, 9]).0.is_empty());
    }

    #[test]
    fn salto_grande_e_irrecuperavel_e_fica_fora_do_cursor() {
        let (f, grandes) = lacunas_do_lote(10, &[5000]);
        assert!(f.is_empty());
        assert_eq!(grandes, vec![faixa(11, 4999)]);
    }
}
