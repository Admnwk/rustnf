// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Em producao, cada nota segue no leiaute em que foi emitida: a 1.01 nos endpoints em uso e a 1.02 nos endpoints
//! novos da Sefin Nacional. O [`EmissorPorLeiaute`] le o leiaute da nota no XML guardado na pasta de notas (o atributo
//! `versao` da NFS-e) e manda a consulta e os eventos dela pelo cliente desse leiaute, sem depender do `[sefin].leiaute`
//! do momento. A emissao e a consulta da DPS seguem a configuracao; a nota que nao esta na pasta, tambem.

use std::path::PathBuf;
use std::sync::Arc;

use async_trait::async_trait;
use rustnf::assinatura::xmldsig;
use rustnf::nfse::adn::{CursorAdn, DocAdn, ResultadoAdn};
use rustnf::nfse::base::{so_alnum, VERSAO_NT009};
use rustnf::nfse::dps::{LEIAUTE_AUTO, LEIAUTE_NT009};
use rustnf::nfse::sefin::Resultado;
use rustnf::nfse::Dps;

use crate::emissao::Emissor;
use crate::notas::{ErroNotas, Notas};

/// O leiaute de uma NFS-e pelo XML: `nt009` quando a raiz traz `versao="1.02"`, `auto` (1.01) nos outros casos.
/// `None` quando o texto nao e' XML.
#[must_use]
pub fn leiaute_do_xml(xml: &str) -> Option<&'static str> {
    let doc = xmldsig::ler(xml).ok()?;
    let versao = doc.root_element().attribute("versao").unwrap_or("");
    Some(if versao.trim() == VERSAO_NT009 {
        LEIAUTE_NT009
    } else {
        LEIAUTE_AUTO
    })
}

/// Dois clientes da Sefin de producao (um por leiaute) e a pasta de notas que diz o leiaute de cada nota.
pub struct EmissorPorLeiaute {
    padrao: Arc<dyn Emissor>,
    leiaute_padrao: &'static str,
    outro: Arc<dyn Emissor>,
    pasta: PathBuf,
}

impl EmissorPorLeiaute {
    /// `padrao` = o cliente do `[sefin].leiaute` (`leiaute_padrao`, `auto` ou `nt009`); `outro` = o do outro leiaute;
    /// `pasta` = a pasta de notas.
    #[must_use]
    pub fn novo(
        padrao: Arc<dyn Emissor>,
        leiaute_padrao: &str,
        outro: Arc<dyn Emissor>,
        pasta: PathBuf,
    ) -> Self {
        let leiaute_padrao = if leiaute_padrao.trim() == LEIAUTE_NT009 {
            LEIAUTE_NT009
        } else {
            LEIAUTE_AUTO
        };
        Self {
            padrao,
            leiaute_padrao,
            outro,
            pasta,
        }
    }

    /// O leiaute da nota guardada na pasta; `None` quando ela nao esta la ou o XML nao le.
    #[must_use]
    pub fn leiaute_da_nota(&self, chave: &str) -> Option<&'static str> {
        let xml = Notas::abrir(&self.pasta)
            .ok()?
            .ler_xml(&so_alnum(chave))
            .ok()?;
        leiaute_do_xml(&xml)
    }

    /// O cliente da nota: o do leiaute dela, ou o da configuracao.
    fn da_nota(&self, chave: &str) -> &dyn Emissor {
        match self.leiaute_da_nota(chave) {
            Some(l) if l != self.leiaute_padrao => self.outro.as_ref(),
            _ => self.padrao.as_ref(),
        }
    }
}

#[async_trait]
impl Emissor for EmissorPorLeiaute {
    fn ambiente(&self) -> u8 {
        self.padrao.ambiente()
    }

    async fn emitir(&self, dps: &Dps) -> Resultado {
        self.padrao.emitir(dps).await
    }

    async fn consultar(&self, chave: &str) -> Resultado {
        self.da_nota(chave).consultar(chave).await
    }

    async fn cancelar(&self, chave: &str, motivo: &str, justificativa: &str) -> Resultado {
        self.da_nota(chave)
            .cancelar(chave, motivo, justificativa)
            .await
    }

    async fn cancelada(&self, chave: &str) -> Resultado {
        self.da_nota(chave).cancelada(chave).await
    }

    async fn consultar_dps(&self, id_dps: &str, com_nota: bool) -> Resultado {
        self.padrao.consultar_dps(id_dps, com_nota).await
    }

    async fn consultar_evento(&self, chave: &str, tipo: &str, sequencia: u32) -> Resultado {
        self.da_nota(chave)
            .consultar_evento(chave, tipo, sequencia)
            .await
    }

    async fn registrar_evento(
        &self,
        tipo: &str,
        chave: &str,
        motivo: &str,
        justificativa: &str,
    ) -> Resultado {
        self.da_nota(chave)
            .registrar_evento(tipo, chave, motivo, justificativa)
            .await
    }

    fn titular(&self) -> String {
        self.padrao.titular()
    }

    async fn primeiro_nsu_recebidas(
        &self,
        data: chrono::NaiveDate,
    ) -> rustnf::nfse::adn::PrimeiroNsuAdn {
        self.padrao.primeiro_nsu_recebidas(data).await
    }

    async fn sincronizar_recebidas(
        &self,
        cursor: &mut CursorAdn,
        max_lotes: usize,
        gravar: &mut (dyn for<'a, 'b> FnMut(&'a [DocAdn], &'b CursorAdn) -> Result<(), ErroNotas>
                  + Send),
    ) -> Result<ResultadoAdn, ErroNotas> {
        self.padrao
            .sincronizar_recebidas(cursor, max_lotes, gravar)
            .await
    }
}

#[cfg(test)]
mod testes {
    use rustnf::nfse::sefin::{ClienteNfse, SEFIN_PRODUCAO, SEFIN_PRODUCAO_102};

    use super::*;
    use crate::notas::Situacao;
    use crate::testes_comuns::PastaTemporaria;
    use crate::testes_sefin::{chave, emissor, nfse_xml, registro, Gravador};

    /// O cliente real de PRODUCAO, no leiaute pedido, sobre o transporte de teste.
    fn de_producao(gravador: &Gravador, leiaute: &str) -> Arc<dyn Emissor> {
        let base = emissor(gravador);
        let c = ClienteNfse::com_transporte(base.certificado.clone(), 1, None, gravador.clone())
            .unwrap()
            .no_leiaute(leiaute)
            .unwrap();
        Arc::new(c)
    }

    /// Pasta com a nota 1 emitida no 1.01 e a nota 2 no 1.02.
    fn pasta_dos_dois_leiautes() -> PastaTemporaria {
        let p = PastaTemporaria::nova("por-leiaute");
        let n = Notas::abrir(p.caminho()).unwrap();
        n.guardar(
            &registro(1, Situacao::Autorizada, "A"),
            &nfse_xml(&chave(1)),
        )
        .unwrap();
        let xml_102 = nfse_xml(&chave(2)).replace("versao=\"1.01\"", "versao=\"1.02\"");
        n.guardar(&registro(2, Situacao::Autorizada, "B"), &xml_102)
            .unwrap();
        p
    }

    fn por_leiaute(
        gravador: &Gravador,
        leiaute: &str,
        pasta: &PastaTemporaria,
    ) -> EmissorPorLeiaute {
        let outro = if leiaute == LEIAUTE_NT009 {
            LEIAUTE_AUTO
        } else {
            LEIAUTE_NT009
        };
        EmissorPorLeiaute::novo(
            de_producao(gravador, leiaute),
            leiaute,
            de_producao(gravador, outro),
            pasta.caminho().to_path_buf(),
        )
    }

    fn base_da_ultima(gravador: &Gravador) -> &'static str {
        let url = gravador.urls().pop().unwrap();
        if url.contains(&format!("{SEFIN_PRODUCAO_102}/")) {
            "1.02"
        } else if url.contains(&format!("{SEFIN_PRODUCAO}/")) {
            "1.01"
        } else {
            panic!("base inesperada: {url}")
        }
    }

    #[test]
    fn o_leiaute_sai_da_versao_da_raiz() {
        assert_eq!(leiaute_do_xml(&nfse_xml(&chave(1))), Some(LEIAUTE_AUTO));
        let v102 = nfse_xml(&chave(1)).replace("versao=\"1.01\"", "versao=\"1.02\"");
        assert_eq!(leiaute_do_xml(&v102), Some(LEIAUTE_NT009));
        // a versao da DPS de dentro nao decide: so' a da raiz
        let so_dps =
            nfse_xml(&chave(1)).replacen("<DPS versao=\"1.01\"", "<DPS versao=\"1.02\"", 1);
        assert_eq!(leiaute_do_xml(&so_dps), Some(LEIAUTE_AUTO));
        assert_eq!(leiaute_do_xml("nao e' xml"), None);
    }

    #[tokio::test]
    async fn com_a_configuracao_no_102_a_nota_101_da_pasta_vai_aos_endpoints_101() {
        let pasta = pasta_dos_dois_leiautes();
        let gravador = Gravador::novo().com_nota(1).com_nota(2).com_nota(3);
        let e = por_leiaute(&gravador, LEIAUTE_NT009, &pasta);
        assert_eq!(e.leiaute_da_nota(&chave(1)), Some(LEIAUTE_AUTO));
        assert_eq!(e.leiaute_da_nota(&chave(2)), Some(LEIAUTE_NT009));
        assert_eq!(e.leiaute_da_nota(&chave(3)), None);

        assert!(e.consultar(&chave(1)).await.ok());
        assert_eq!(base_da_ultima(&gravador), "1.01");
        assert!(e.consultar(&chave(2)).await.ok());
        assert_eq!(base_da_ultima(&gravador), "1.02");
        // fora da pasta: a configuracao
        assert!(e.consultar(&chave(3)).await.ok());
        assert_eq!(base_da_ultima(&gravador), "1.02");
        assert_eq!(e.ambiente(), 1);
    }

    #[tokio::test]
    async fn com_a_configuracao_no_101_a_nota_102_da_pasta_vai_aos_endpoints_102() {
        let pasta = pasta_dos_dois_leiautes();
        let gravador = Gravador::novo()
            .com_nota(1)
            .com_nota(2)
            .com_evento(2, "101101", 1)
            .com_evento(1, "101101", 1);
        let e = por_leiaute(&gravador, LEIAUTE_AUTO, &pasta);

        e.consultar_evento(&chave(2), "101101", 1).await;
        assert_eq!(base_da_ultima(&gravador), "1.02");
        e.consultar_evento(&chave(1), "101101", 1).await;
        assert_eq!(base_da_ultima(&gravador), "1.01");
        e.cancelada(&chave(2)).await;
        assert_eq!(base_da_ultima(&gravador), "1.02");
        e.consultar(&chave(1)).await;
        assert_eq!(base_da_ultima(&gravador), "1.01");
    }

    #[tokio::test]
    async fn cancelamento_e_evento_da_nota_vao_pelo_leiaute_dela() {
        let pasta = pasta_dos_dois_leiautes();
        let gravador = Gravador::novo()
            .com_nota(1)
            .com_nota(2)
            .evento_registrado(2, "101101")
            .evento_registrado(1, "101103");
        let e = por_leiaute(&gravador, LEIAUTE_AUTO, &pasta);
        let r = e
            .cancelar(&chave(2), "1", "Erro na emissao da nota fiscal")
            .await;
        assert_eq!(base_da_ultima(&gravador), "1.02", "{}", r.frase);
        let gravador1 = Gravador::novo().evento_registrado(1, "101103");
        let e1 = por_leiaute(&gravador1, LEIAUTE_NT009, &pasta);
        let r = e1
            .registrar_evento("101103", &chave(1), "1", "Pedido de analise fiscal da nota")
            .await;
        assert_eq!(base_da_ultima(&gravador1), "1.01", "{}", r.frase);
    }

    #[tokio::test]
    async fn emissao_e_consulta_da_dps_seguem_a_configuracao() {
        let pasta = pasta_dos_dois_leiautes();
        let gravador = Gravador::novo().com_dps(1);
        let e = por_leiaute(&gravador, LEIAUTE_NT009, &pasta);
        e.consultar_dps(&crate::testes_sefin::id_dps(1), false)
            .await;
        assert_eq!(base_da_ultima(&gravador), "1.02");
        let e = por_leiaute(&gravador, LEIAUTE_AUTO, &pasta);
        e.consultar_dps(&crate::testes_sefin::id_dps(1), false)
            .await;
        assert_eq!(base_da_ultima(&gravador), "1.01");
        assert!(!e.titular().is_empty());
    }
}
