// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! As NFS-e enviadas que ficaram sem resposta da Sefin (`<pasta>/sem_resposta/<serie>-<numero>.json`): a nota PODE existir, e
//! sem esta anotacao so' quem viu a mensagem na hora saberia. Sai daqui quando a Sefin responde pela mesma DPS.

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

impl Notas {
    fn caminho_sem_resposta(&self, serie: &str, numero: u64) -> Result<PathBuf, ErroNotas> {
        let serie = serie_normal(serie)?;
        Ok(self
            .pasta
            .join(PASTA)
            .join(format!("{serie}-{numero}.json")))
    }

    /// Anota a DPS que ficou sem resposta. A mesma serie e numero troca a anotacao.
    ///
    /// # Errors
    ///
    /// [`ErroNotas::SerieInvalida`], [`ErroNotas::Bloqueada`] ou erro de pasta.
    pub fn anotar_sem_resposta(&self, s: &SemResposta) -> Result<(), ErroNotas> {
        let caminho = self.caminho_sem_resposta(&s.serie, s.numero)?;
        let _trava = Trava::obter(&self.pasta)?;
        std::fs::create_dir_all(self.pasta.join(PASTA)).map_err(|_| ErroNotas::Gravacao)?;
        gravar_json(&caminho, s)
    }

    /// A Sefin respondeu pela DPS: a anotacao sai. Sem anotacao, nada a fazer.
    ///
    /// # Errors
    ///
    /// [`ErroNotas::SerieInvalida`], [`ErroNotas::Bloqueada`] ou erro de pasta.
    pub fn esquecer_sem_resposta(&self, serie: &str, numero: u64) -> Result<(), ErroNotas> {
        let caminho = self.caminho_sem_resposta(serie, numero)?;
        if !caminho.exists() {
            return Ok(());
        }
        let _trava = Trava::obter(&self.pasta)?;
        match std::fs::remove_file(&caminho) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(ErroNotas::Gravacao),
            _ => Ok(()),
        }
    }

    /// As DPS sem resposta, da mais antiga para a mais nova.
    ///
    /// # Errors
    ///
    /// Erro de pasta, ou [`ErroNotas::Corrompido`] se uma anotacao nao se le: a nota que ela aponta pode existir.
    pub fn sem_resposta(&self) -> Result<Vec<SemResposta>, ErroNotas> {
        let itens = match std::fs::read_dir(self.pasta.join(PASTA)) {
            Ok(i) => i,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(_) => return Err(ErroNotas::Leitura),
        };
        let mut todas: Vec<SemResposta> = Vec::new();
        for item in itens {
            let caminho = item.map_err(|_| ErroNotas::Leitura)?.path();
            if caminho.extension().is_some_and(|e| e == "json") {
                todas.push(ler_json(&caminho)?);
            }
        }
        todas.sort_by(|a, b| (a.enviada_em, a.numero).cmp(&(b.enviada_em, b.numero)));
        Ok(todas)
    }
}
