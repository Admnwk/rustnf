// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A nota da pasta so' vai a Sefin do ambiente em que foi emitida. A pasta de notas e' a mesma na producao restrita e na
//! producao; com a configuracao no outro ambiente, a Sefin responde que a nota nao existe, e quem le entende que ela se
//! perdeu ou que o evento nao foi registrado. O [`EmissorDoAmbiente`] recusa antes do envio, com o ambiente da nota.

use std::path::PathBuf;
use std::sync::Arc;

use async_trait::async_trait;
use rustnf::nfse::adn::{CursorAdn, DocAdn, PrimeiroNsuAdn, ResultadoAdn};
use rustnf::nfse::base::so_alnum;
use rustnf::nfse::leitura::ler_nfse;
use rustnf::nfse::sefin::{Resultado, Status};
use rustnf::nfse::Dps;

use crate::emissao::Emissor;
use crate::notas::{ErroNotas, Notas};

/// O emissor de sempre, com a pasta de notas que diz o ambiente de cada nota. A nota que nao esta na pasta segue: quem
/// responde e' a Sefin.
pub struct EmissorDoAmbiente {
    dentro: Arc<dyn Emissor>,
    pasta: PathBuf,
}

fn nome_do(teste: bool) -> &'static str {
    if teste {
        "producao restrita (teste)"
    } else {
        "producao"
    }
}

/// A DPS que a Sefin deste ambiente (1 producao, 2 producao restrita) nao conhece gerou uma nota da pasta no OUTRO ambiente? A
/// frase que diz isso. O numero da DPS pode existir nos dois, entao a pergunta vai a Sefin antes.
#[must_use]
pub fn dps_de_outro_ambiente(notas: &Notas, id_dps: &str, ambiente: u8) -> Option<String> {
    let id = so_alnum(id_dps);
    let numero: u64 = id.get(30..)?.parse().ok()?;
    // CALADO-OK: a pasta que nao se le nao muda a resposta da Sefin, que ja' e' "nao encontrada"
    let nota = notas.listar().ok()?.into_iter().find(|r| {
        r.numero_dps.parse() == Ok(numero)
            && notas.ambiente_de_teste(r) == Some(ambiente != 2)
            && notas
                .ler_xml(&r.chave)
                .ok()
                .and_then(|x| ler_nfse(&x).ok())
                .is_some_and(|n| so_alnum(&n.id_dps) == id)
    })?;
    Some(format!(
        "a nota desta DPS (NFS-e {}) e' de {}, e a configuracao esta em {}: volte ao ambiente dela para consulta-la",
        nota.numero,
        nome_do(ambiente != 2),
        nome_do(ambiente == 2)
    ))
}

impl EmissorDoAmbiente {
    /// `dentro` = o emissor da configuracao; `pasta` = a pasta de notas.
    #[must_use]
    pub fn novo(dentro: Arc<dyn Emissor>, pasta: PathBuf) -> Self {
        Self { dentro, pasta }
    }

    /// A recusa da nota que e' do outro ambiente, com a forma das recusas locais do cliente (`Erro` sem HTTP).
    fn de_outro_ambiente(&self, chave: &str) -> Option<Resultado> {
        // CALADO-OK: sem a nota na pasta, com o XML dela ilegivel ou com a pasta que nao abre, o pedido segue e quem responde e'
        // a Sefin. O cancelamento tem prazo e nao pode depender da pasta: ela que nao grava ja' vira aviso no resultado
        let notas = Notas::abrir(&self.pasta).ok()?;
        let nota = notas.registro(&so_alnum(chave)).ok()?;
        let de_teste = notas.ambiente_de_teste(&nota)?;
        if de_teste == (self.ambiente() == 2) {
            return None;
        }
        Some(Resultado {
            status: Status::Erro,
            frase: format!(
                "a NFS-e {} e' de {}, e a configuracao esta em {}: volte ao ambiente dela. Nada foi enviado",
                nota.numero,
                nome_do(de_teste),
                nome_do(!de_teste)
            ),
            chave: String::new(),
            id_dps: String::new(),
            nfse: None,
            xml_assinado: String::new(),
            xml_retorno: String::new(),
            erros: Vec::new(),
            alertas: Vec::new(),
            http: 0,
            recuperada: false,
            corpo: None,
            detalhe: String::new(),
        })
    }
}

#[async_trait]
impl Emissor for EmissorDoAmbiente {
    fn ambiente(&self) -> u8 {
        self.dentro.ambiente()
    }

    async fn emitir(&self, dps: &Dps) -> Resultado {
        // a nota que esta DPS substitui tambem e' pedida pela chave
        let substituida = dps.substituicao.as_ref();
        match substituida.and_then(|s| self.de_outro_ambiente(&s.chave)) {
            Some(recusa) => recusa,
            None => self.dentro.emitir(dps).await,
        }
    }

    async fn consultar(&self, chave: &str) -> Resultado {
        match self.de_outro_ambiente(chave) {
            Some(recusa) => recusa,
            None => self.dentro.consultar(chave).await,
        }
    }

    async fn cancelar(&self, chave: &str, motivo: &str, justificativa: &str) -> Resultado {
        match self.de_outro_ambiente(chave) {
            Some(recusa) => recusa,
            None => self.dentro.cancelar(chave, motivo, justificativa).await,
        }
    }

    async fn cancelada(&self, chave: &str) -> Resultado {
        match self.de_outro_ambiente(chave) {
            Some(recusa) => recusa,
            None => self.dentro.cancelada(chave).await,
        }
    }

    async fn consultar_dps(&self, id_dps: &str, com_nota: bool) -> Resultado {
        let mut r = self.dentro.consultar_dps(id_dps, com_nota).await;
        if r.status == Status::NaoEncontrada {
            // CALADO-OK: sem a pasta, fica a resposta da Sefin
            if let Some(frase) = Notas::abrir(&self.pasta)
                .ok()
                .and_then(|n| dps_de_outro_ambiente(&n, id_dps, self.ambiente()))
            {
                r.frase = format!("{} Mas {frase}.", r.frase);
            }
        }
        r
    }

    async fn consultar_evento(&self, chave: &str, tipo: &str, sequencia: u32) -> Resultado {
        match self.de_outro_ambiente(chave) {
            Some(recusa) => recusa,
            None => self.dentro.consultar_evento(chave, tipo, sequencia).await,
        }
    }

    async fn registrar_evento(
        &self,
        tipo: &str,
        chave: &str,
        motivo: &str,
        justificativa: &str,
    ) -> Resultado {
        match self.de_outro_ambiente(chave) {
            Some(recusa) => recusa,
            None => {
                self.dentro
                    .registrar_evento(tipo, chave, motivo, justificativa)
                    .await
            }
        }
    }

    fn titular(&self) -> String {
        self.dentro.titular()
    }

    async fn primeiro_nsu_recebidas(&self, data: chrono::NaiveDate) -> PrimeiroNsuAdn {
        self.dentro.primeiro_nsu_recebidas(data).await
    }

    async fn sincronizar_recebidas(
        &self,
        cursor: &mut CursorAdn,
        max_lotes: usize,
        gravar: &mut (dyn for<'a, 'b> FnMut(&'a [DocAdn], &'b CursorAdn) -> Result<(), ErroNotas>
                  + Send),
    ) -> Result<ResultadoAdn, ErroNotas> {
        self.dentro
            .sincronizar_recebidas(cursor, max_lotes, gravar)
            .await
    }
}

#[cfg(test)]
mod testes {
    use std::time::Duration;

    use rustnf::nfse::eventos::ANALISE_FISCAL;
    use rustnf::nfse::sefin::ClienteNfse;
    use rustnf::nfse::Substituicao;

    use super::*;
    use crate::atualizacao::atualizar_lista;
    use crate::erro::Erro;
    use crate::notas::Situacao;
    use crate::testes_sefin::{
        chave, emissor, id_dps, nfse_xml, pasta_com, registro, situacao_de, Gravador,
    };
    use crate::{emissao, eventos, pedido};

    const MOTIVO: &str = "Justificativa de teste do evento";

    /// O cliente real, no ambiente pedido, sobre o transporte de teste.
    fn no_ambiente(g: &Gravador, ambiente: u8, pasta: &std::path::Path) -> EmissorDoAmbiente {
        let c =
            ClienteNfse::com_transporte(emissor(g).certificado.clone(), ambiente, None, g.clone())
                .unwrap();
        EmissorDoAmbiente::novo(Arc::new(c), pasta.to_path_buf())
    }

    #[tokio::test]
    async fn a_nota_de_teste_com_a_configuracao_em_producao_nao_vai_a_rede() {
        let (pasta, notas) = pasta_com("por-ambiente", &[]);
        let r = registro(1, Situacao::Autorizada, "A");
        notas.guardar(&r, &nfse_xml(&chave(1))).unwrap();
        let g = Gravador::novo();
        let e = no_ambiente(&g, 1, pasta.caminho());
        // a chave colada com espacos e pontos e' a mesma nota
        let colada = format!(
            "{} {}.{}",
            &chave(1)[..4],
            &chave(1)[4..20],
            &chave(1)[20..]
        );
        for ch in [chave(1), colada] {
            let recusas = [
                emissao::consultar(&e, &ch).await,
                emissao::consultar_evento(&e, &ch, ANALISE_FISCAL, 1).await,
                pedido::cancelar_pedido(&e, &ch, "1", MOTIVO, Some(&notas)).await,
                eventos::registrar_evento_pedido(
                    &e,
                    ANALISE_FISCAL,
                    &ch,
                    "1",
                    MOTIVO,
                    Some(&notas),
                )
                .await,
            ];
            for (i, r) in recusas.into_iter().enumerate() {
                let erro = r.unwrap_err();
                assert!(matches!(erro, Erro::Recusa { .. }), "{i}: {erro:?}");
                let m = erro.to_string();
                assert!(
                    m.contains("e' de producao restrita (teste)")
                        && m.contains("volte ao ambiente dela"),
                    "{i}: {m}"
                );
            }
            assert_eq!(e.cancelada(&ch).await.status, Status::Erro);
            // a nota nova que substituiria a do outro ambiente
            let dps = Dps {
                substituicao: Some(Substituicao {
                    chave: ch.clone(),
                    ..Substituicao::default()
                }),
                ..Dps::default()
            };
            let r = e.emitir(&dps).await;
            assert_eq!((r.status, r.http), (Status::Erro, 0));
            assert!(r.frase.contains("volte ao ambiente dela"), "{}", r.frase);
        }
        // o lote diz o motivo na linha da nota
        let lote = atualizar_lista(&e, &notas, &[r], Duration::ZERO, &mut |_, _| true).await;
        assert!(
            format!("{lote:?}").contains("volte ao ambiente dela"),
            "{lote:?}"
        );
        assert!(g.urls().is_empty(), "nada foi a rede: {:?}", g.urls());
        assert_eq!(situacao_de(&notas, 1), Situacao::Autorizada);
    }

    /// O numero da DPS pode existir nos dois ambientes: a Sefin responde primeiro, e so' o "nao encontrada" ganha o aviso.
    #[tokio::test]
    async fn a_dps_que_gerou_nota_no_outro_ambiente_e_dita_quando_a_sefin_nao_a_acha() {
        let (pasta, notas) = pasta_com("por-ambiente-dps", &[]);
        let id = id_dps(1);
        let xml = nfse_xml(&chave(1)).replace("Id=\"DPS1\"", &format!("Id=\"{id}\""));
        let mut r = registro(1, Situacao::Autorizada, "A");
        r.numero_dps = "1".into();
        notas.guardar(&r, &xml).unwrap();
        let vazia = Gravador::novo();
        let r = no_ambiente(&vazia, 1, pasta.caminho())
            .consultar_dps(&id, false)
            .await;
        assert_eq!(r.status, Status::NaoEncontrada);
        assert!(r.frase.contains("volte ao ambiente dela"), "{}", r.frase);
        // outra DPS, e a mesma no ambiente dela: a resposta de sempre
        for (ambiente, id) in [(1, id_dps(2)), (2, id)] {
            let r = no_ambiente(&vazia, ambiente, pasta.caminho())
                .consultar_dps(&id, false)
                .await;
            assert_eq!(r.status, Status::NaoEncontrada);
            assert!(!r.frase.contains("ambiente"), "{}", r.frase);
        }
        // a DPS que existe tambem aqui se consulta
        let achada = Gravador::novo().com_dps(1).com_nota(1);
        let r = no_ambiente(&achada, 1, pasta.caminho())
            .consultar_dps(&id_dps(1), false)
            .await;
        assert!(r.ok(), "{}", r.frase);
    }

    #[tokio::test]
    async fn no_ambiente_da_nota_e_para_a_que_nao_esta_na_pasta_o_pedido_segue() {
        let (pasta, notas) = pasta_com("por-ambiente-segue", &[]);
        notas
            .guardar(
                &registro(1, Situacao::Autorizada, "A"),
                &nfse_xml(&chave(1)),
            )
            .unwrap();
        // o XML que nao diz o ambiente nao e' de producao nem de teste
        notas
            .guardar(
                &registro(3, Situacao::Autorizada, "C"),
                &nfse_xml(&chave(3)).replace("<tpAmb>2</tpAmb>", ""),
            )
            .unwrap();
        let g = Gravador::novo().com_nota(1).com_nota(2).com_nota(3);
        let restrita = no_ambiente(&g, 2, pasta.caminho());
        assert!(restrita.consultar(&chave(1)).await.ok());
        let producao = no_ambiente(&g, 1, pasta.caminho());
        assert!(producao.consultar(&chave(2)).await.ok());
        assert!(restrita.consultar(&chave(3)).await.ok());
        assert!(producao.consultar(&chave(3)).await.ok());
        assert_eq!(g.urls().len(), 4);
    }
}
