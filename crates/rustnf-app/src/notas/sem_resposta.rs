// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! As NFS-e enviadas que ainda nao tem resposta da Sefin (`<pasta>/sem_resposta/<serie>-<numero>-<ambiente>.json`): a nota PODE
//! existir, e sem esta anotacao so' quem viu a mensagem na hora saberia. E' gravada ANTES do envio (o programa pode morrer
//! esperando) e sai quando a Sefin responde pela mesma DPS.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use super::trava::Trava;
use super::{gravar_json, ler_json, quantas, serie_normal, ErroNotas, Notas, Por};

const PASTA: &str = "sem_resposta";

/// Uma DPS enviada sem que a Sefin confirmasse nada.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SemResposta {
    pub serie: String,
    pub numero: u64,
    /// O Id da DPS (45 posicoes), por onde se pergunta a Sefin se a nota existe.
    pub id_dps: String,
    /// 1 producao, 2 producao restrita (testes): so' se confere no mesmo ambiente.
    pub ambiente: u8,
    /// Quando foi enviada (segundos Unix).
    pub enviada_em: i64,
    pub tomador_nome: String,
    pub valor_servico: String,
    /// Quando saiu a PRIMEIRA tentativa com este numero (0 = anotacao de versao anterior).
    #[serde(skip_serializing_if = "zero")]
    pub primeira_em: i64,
    /// O resumo da chave de idempotencia do pedido (vazio = emitida sem chave). Outro pedido com chave nao toma este numero.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub pedido: String,
}

#[allow(clippy::trivially_copy_pass_by_ref)] // a forma que o serde pede
fn zero(n: &i64) -> bool {
    *n == 0
}

impl SemResposta {
    /// `producao` ou `teste`; `None` = a anotacao nao diz, e a nota pode ser de producao.
    #[must_use]
    pub fn ambiente_em_palavras(&self) -> Option<&'static str> {
        match self.ambiente {
            1 => Some("producao"),
            2 => Some("teste"),
            _ => None,
        }
    }

    /// Como a pessoa a reconhece: `DPS 1/15, Fulano, 150.00`.
    #[must_use]
    pub fn frase(&self) -> String {
        let mut partes = vec![format!("DPS {}/{}", self.serie, self.numero)];
        partes.extend(
            [&self.tomador_nome, &self.valor_servico]
                .into_iter()
                .filter(|t| !t.is_empty())
                .cloned(),
        );
        partes.join(", ")
    }
}

fn ler_se_existe(caminho: &std::path::Path) -> Result<Option<SemResposta>, ErroNotas> {
    let ha = crate::disco::ha(caminho).map_err(|_| ErroNotas::Leitura)?;
    ha.then(|| ler_json(caminho)).transpose()
}

impl Notas {
    fn caminho_sem_resposta(&self, s: &SemResposta) -> Result<PathBuf, ErroNotas> {
        // o numero de teste e o de producao sao de contagens da Sefin diferentes: um nao apaga o outro
        let ambiente = if s.ambiente == 1 { "producao" } else { "teste" };
        let nome = format!("{}-{}-{ambiente}.json", serie_normal(&s.serie)?, s.numero);
        Ok(self.pasta.join(PASTA).join(nome))
    }

    /// Anota a DPS que vai ser enviada. A mesma serie, numero e ambiente troca a anotacao; devolve a que estava la'.
    ///
    /// # Errors
    ///
    /// [`ErroNotas::SerieInvalida`], [`ErroNotas::Bloqueada`], [`ErroNotas::Corrompido`] ou erro de pasta.
    pub fn anotar_sem_resposta(&self, s: &SemResposta) -> Result<Option<SemResposta>, ErroNotas> {
        let caminho = self.caminho_sem_resposta(s)?;
        let _trava = Trava::obter(&self.pasta)?;
        crate::disco::create_dir_all(self.pasta.join(PASTA)).map_err(|_| ErroNotas::Gravacao)?;
        let antes = ler_se_existe(&caminho)?;
        gravar_json(&caminho, s)?;
        Ok(antes)
    }

    /// A anotacao que ja' esta' na pasta com a serie, o numero e o ambiente de `s`. So' ela e' lida: outra ilegivel nao atrapalha.
    ///
    /// # Errors
    ///
    /// Os de [`Notas::anotar_sem_resposta`].
    pub fn a_mesma_sem_resposta(
        &self,
        s: &SemResposta,
    ) -> Result<Option<SemResposta>, ErroNotas> {
        let caminho = self.caminho_sem_resposta(s)?;
        let _trava = Trava::obter(&self.pasta)?;
        ler_se_existe(&caminho)
    }

    /// O numero `n` esta com a DPS sem resposta de OUTRO pedido? So' duas chaves de idempotencia diferentes dizem isso: a Sefin
    /// devolveria a nota de um como se fosse a do outro, e uma das duas vendas ficaria sem nota. Sem chave de um dos lados pode
    /// ser a mesma venda refeita: o numero se repete de proposito, e e' assim que a nota perdida aparece.
    pub(crate) fn e_de_outro_pedido(
        &self,
        serie: &str,
        n: u64,
        ambiente: u8,
        pedido: &str,
    ) -> Result<bool, ErroNotas> {
        if pedido.is_empty() {
            return Ok(false);
        }
        let caminho = self.caminho_sem_resposta(&SemResposta {
            serie: serie.to_string(),
            numero: n,
            ambiente,
            ..SemResposta::default()
        })?;
        Ok(ler_se_existe(&caminho)?.is_some_and(|s| !s.pedido.is_empty() && s.pedido != pedido))
    }

    /// A DPS `s` se resolveu: a anotacao sai, ou volta a ser a `de_antes` (a de uma tentativa anterior com o mesmo numero, que
    /// ainda ninguem conferiu). Se a anotacao de agora ja e' outra, fica como esta.
    ///
    /// # Errors
    ///
    /// Os de [`Notas::anotar_sem_resposta`].
    pub fn esquecer_sem_resposta(
        &self,
        s: &SemResposta,
        de_antes: Option<&SemResposta>,
    ) -> Result<(), ErroNotas> {
        let caminho = self.caminho_sem_resposta(s)?;
        if !crate::disco::ha(&caminho).map_err(|_| ErroNotas::Leitura)? {
            return Ok(());
        }
        let _trava = Trava::obter(&self.pasta)?;
        if ler_se_existe(&caminho)?.as_ref() != Some(s) {
            return Ok(());
        }
        if let Some(antes) = de_antes {
            return gravar_json(&caminho, antes);
        }
        match crate::disco::remove_file(&caminho) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(ErroNotas::Gravacao),
            _ => Ok(()),
        }
    }

    /// As DPS sem resposta, da mais antiga para a mais nova.
    ///
    /// # Errors
    ///
    /// Erro de pasta, [`ErroNotas::Bloqueada`], ou [`ErroNotas::Corrompido`] se uma anotacao nao se le: a nota que ela aponta pode
    /// existir.
    pub fn sem_resposta(&self) -> Result<Vec<SemResposta>, ErroNotas> {
        let pasta = self.pasta.join(PASTA);
        if !crate::disco::ha(&pasta).map_err(|_| ErroNotas::Leitura)? {
            return Ok(Vec::new());
        }
        // com a trava: toda emissao anota e apaga, e o arquivo no meio da troca nao se le
        let _trava = Trava::obter(&self.pasta)?;
        let itens = crate::disco::read_dir(pasta).map_err(|_| ErroNotas::Leitura)?;
        let mut todas: Vec<SemResposta> = Vec::new();
        for item in itens {
            let caminho = item.map_err(|_| ErroNotas::Leitura)?.path();
            if caminho.extension().is_some_and(|e| e == "json") {
                let s: SemResposta = ler_json(&caminho)?;
                if s.numero == 0 {
                    return Err(ErroNotas::Corrompido);
                }
                todas.push(s);
            }
        }
        todas.sort_by_key(|s| (s.enviada_em, s.numero));
        Ok(todas)
    }
    /// Quantas DPS sem resposta podem ser do mes `mes` (`AAAA-MM`): na emissao, as enviadas nele; na competencia, as enviadas dele
    /// em diante, porque a anotacao nao guarda a competencia, que pode ser anterior ao envio. A de teste so' conta com a NFS-e em
    /// teste. `None` = as anotacoes nao se leem agora.
    #[must_use]
    pub fn sem_resposta_do_mes(&self, mes: &str, por: Por, em_teste: bool) -> Option<usize> {
        let lista = self.sem_resposta().ok()?;
        let de_brasilia = chrono::FixedOffset::west_opt(3 * 3600)?;
        let mes = mes.trim();
        let conta = lista
            .iter()
            // so' a que se diz de teste fica fora: a que nao diz o ambiente pode ser de producao
            .filter(|s| s.ambiente != 2 || em_teste)
            .filter(|s| {
                // a data que nao se le entra na conta: a duvida e' dita, nao escondida
                chrono::DateTime::from_timestamp(s.enviada_em, 0).is_none_or(|d| {
                    let enviada = d.with_timezone(&de_brasilia).format("%Y-%m").to_string();
                    match por {
                        Por::Emissao => enviada == mes,
                        Por::Competencia => enviada.as_str() >= mes,
                    }
                })
            })
            .count();
        Some(conta)
    }
}

/// O aviso da conta de [`Notas::sem_resposta_do_mes`]; `None` se nao ha' nenhuma.
#[must_use]
pub fn frase_sem_resposta(quantas_sao: Option<usize>) -> Option<String> {
    match quantas_sao {
        Some(0) => None,
        Some(n) => Some(format!(
            "{} sem resposta da Sefin {} fora da conta e {} ter sido {}: confira a situação antes de fechar o mês.",
            quantas(n, "nota de serviço enviada", "notas de serviço enviadas"),
            if n == 1 { "está" } else { "estão" },
            if n == 1 { "pode" } else { "podem" },
            if n == 1 { "emitida" } else { "emitidas" }
        )),
        None => Some(
            "Não deu para ler agora as notas de serviço sem resposta da Sefin: pode haver nota fora da conta. Tente de novo."
                .into(),
        ),
    }
}
