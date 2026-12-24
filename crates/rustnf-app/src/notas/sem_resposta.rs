// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! As NFS-e enviadas que ainda nao tem resposta da Sefin (`<pasta>/sem_resposta/<serie>-<numero>-<ambiente>.json`): a nota PODE
//! existir, e sem esta anotacao so' quem viu a mensagem na hora saberia. E' gravada ANTES do envio (o programa pode morrer
//! esperando) e sai quando a Sefin responde pela mesma DPS.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use super::trava::Trava;
use super::{gravar_json, ler_json, serie_normal, ErroNotas, Notas};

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
}

impl SemResposta {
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
    caminho.exists().then(|| ler_json(caminho)).transpose()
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
        std::fs::create_dir_all(self.pasta.join(PASTA)).map_err(|_| ErroNotas::Gravacao)?;
        let antes = ler_se_existe(&caminho)?;
        gravar_json(&caminho, s)?;
        Ok(antes)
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
        if !caminho.exists() {
            return Ok(());
        }
        let _trava = Trava::obter(&self.pasta)?;
        if ler_se_existe(&caminho)?.as_ref() != Some(s) {
            return Ok(());
        }
        if let Some(antes) = de_antes {
            return gravar_json(&caminho, antes);
        }
        match std::fs::remove_file(&caminho) {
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
        if !pasta.exists() {
            return Ok(Vec::new());
        }
        // com a trava: toda emissao anota e apaga, e o arquivo no meio da troca nao se le
        let _trava = Trava::obter(&self.pasta)?;
        let itens = std::fs::read_dir(pasta).map_err(|_| ErroNotas::Leitura)?;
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
}
