// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Abre o certificado A1 e monta o cliente real da Sefin Nacional: o que a linha de comando e a interface de desktop
//! compartilham. As mensagens de erro nunca citam o caminho do arquivo nem a senha.

use std::io::Read;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use rustnf::assinatura::cert_a1::{self, Certificado};
use rustnf::assinatura::xmldsig::Algoritmo;
use rustnf::nfse::dps::{LEIAUTE_AUTO, LEIAUTE_NT009};
use rustnf::nfse::sefin::ClienteNfse;
use zeroize::Zeroizing;

use crate::config::Sefin;
use crate::emissao::Emissor;
use crate::erro::Erro;
use crate::por_ambiente::EmissorDoAmbiente;
use crate::por_leiaute::EmissorPorLeiaute;
use crate::segredo::Segredo;

/// Teto do arquivo do certificado: 16 MiB.
pub const LIMITE_PFX: u64 = 16 * 1024 * 1024;

const O_QUE: &str = "o certificado";

/// Os bytes do arquivo `.pfx`/`.p12`, que sao zerados da memoria ao serem soltos.
///
/// # Errors
///
/// [`Erro::Entrada`] se o arquivo nao existir, nao abrir ou passar do teto.
pub fn ler_pfx(caminho: &Path) -> Result<Zeroizing<Vec<u8>>, Erro> {
    let arquivo = std::fs::File::open(caminho).map_err(|e| {
        Erro::Entrada(match e.kind() {
            std::io::ErrorKind::NotFound => format!("{O_QUE}: arquivo nao encontrado"),
            _ => format!("nao foi possivel abrir {O_QUE}"),
        })
    })?;
    let mut bytes = Zeroizing::new(Vec::new());
    arquivo
        .take(LIMITE_PFX + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| Erro::Entrada(format!("nao foi possivel ler {O_QUE}")))?;
    if bytes.len() as u64 > LIMITE_PFX {
        return Err(Erro::Entrada(format!("{O_QUE} passa de 16 MiB")));
    }
    Ok(bytes)
}

/// Abre o `.pfx` com a senha.
///
/// # Errors
///
/// [`Erro::Entrada`] se o arquivo nao abrir ou a senha nao servir.
pub fn abrir(pfx: &Path, senha: &Segredo) -> Result<Certificado, Erro> {
    let bytes = ler_pfx(pfx)?;
    cert_a1::carregar(&bytes, senha.expor()).map_err(|e| Erro::Entrada(e.to_string()))
}

/// So' confere que a senha abre o certificado.
///
/// # Errors
///
/// Os mesmos de [`abrir`].
pub fn conferir(pfx: &Path, senha: &Segredo) -> Result<(), Erro> {
    abrir(pfx, senha).map(|_| ())
}

/// Em producao so' vale endereco do governo. A nota que um servidor de teste "autoriza" em producao sairia no DANFE igual a
/// uma nota de verdade, sem o "SEM VALOR FISCAL", que so' a homologacao imprime. `de_fora` = o host trocado que nao e' do
/// governo; `secao` = onde ele esta na configuracao.
///
/// # Errors
///
/// [`Erro::Uso`] em producao com `de_fora`.
pub(crate) fn so_oficial_em_producao(
    secao: &str,
    producao: bool,
    de_fora: Option<&str>,
) -> Result<(), Erro> {
    match de_fora.filter(|_| producao) {
        None => Ok(()),
        Some(host) => Err(Erro::Uso(format!(
            "em producao, so' vale endereco do governo (.gov.br), e {secao} tem {host}: apague {secao}, ou use esse endereco so' no \
             ambiente de teste. Nada foi enviado"
        ))),
    }
}

/// Os enderecos da NFS-e que trocam os oficiais (`[sefin.urls]`) e a raiz de confianca a mais (`[sefin].ca_pem`), para um
/// servidor de teste. O padrao (`Enderecos::default()`) e' o servico oficial.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Enderecos {
    sefin: Option<String>,
    adn: Option<String>,
    ca_pem: Option<Vec<u8>>,
    /// O host que nao e' do governo, se houver.
    nao_oficial: Option<String>,
}

impl Enderecos {
    /// Os da configuracao, com a raiz ja lida do arquivo.
    ///
    /// # Errors
    ///
    /// [`Erro::Entrada`] se o arquivo de `[sefin].ca_pem` nao existe ou nao abre (a mensagem nao cita o caminho).
    pub fn da_config(sefin: &Sefin) -> Result<Self, Erro> {
        Ok(Self {
            sefin: sefin.urls.get("sefin").cloned(),
            adn: sefin.urls.get("adn").cloned(),
            ca_pem: ler_raiz(&sefin.ca_pem, "[sefin].ca_pem")?,
            nao_oficial: sefin.endereco_nao_oficial(),
        })
    }
}

/// O arquivo PEM da raiz de confianca a mais (caminho vazio = nenhuma); `campo` = de onde veio, para a mensagem.
pub(crate) fn ler_raiz(caminho: &str, campo: &str) -> Result<Option<Vec<u8>>, Erro> {
    if caminho.is_empty() {
        return Ok(None);
    }
    std::fs::read(caminho).map(Some).map_err(|e| {
        Erro::Entrada(if e.kind() == std::io::ErrorKind::NotFound {
            format!("a raiz de confianca ({campo}): arquivo nao encontrado")
        } else {
            format!("nao foi possivel ler a raiz de confianca ({campo})")
        })
    })
}

/// Monta o cliente real da Sefin Nacional (`ambiente` 1 producao, 2 producao restrita) com o certificado aberto.
/// `leiaute` = o `[sefin].leiaute` (`auto` ou `nt009`): em producao, `nt009` usa os endpoints 1.02. `folga_relogio_s` =
/// o `[sefin].folga_relogio_s`: o `dhEvento` dos eventos recua essa folga, como o `dhEmi` (E1843). `enderecos` = os
/// oficiais ou os da configuracao ([`Enderecos::da_config`]).
///
/// # Errors
///
/// [`Erro`] se o certificado nao servir para o TLS mutuo, ou a raiz e os enderecos de `enderecos` para a conexao; em
/// producao, o endereco que nao e' do governo.
pub fn cliente(
    certificado: Certificado,
    ambiente: u8,
    algoritmo: Algoritmo,
    tempo_limite: Duration,
    leiaute: &str,
    folga_relogio_s: u32,
    enderecos: &Enderecos,
) -> Result<ClienteNfse<rustnf::nfse::sefin::TransporteHttps>, Erro> {
    so_oficial_em_producao(
        "[sefin.urls]",
        ambiente == 1,
        enderecos.nao_oficial.as_deref(),
    )?;
    let mut cliente = ClienteNfse::real(
        certificado,
        ambiente,
        enderecos.sefin.as_deref(),
        enderecos.ca_pem.as_deref(),
        tempo_limite,
    )?
    .no_leiaute(leiaute)?;
    if let Some(adn) = &enderecos.adn {
        cliente = cliente.com_adn(adn)?;
    }
    cliente.algoritmo = algoritmo;
    cliente.folga_relogio_s = folga_relogio_s;
    Ok(cliente)
}

/// Abre o `.pfx` e monta o emissor da Sefin para o ambiente (veja [`emissor_do_certificado`]).
///
/// # Errors
///
/// Os mesmos de [`abrir`] e de [`cliente`].
#[allow(clippy::too_many_arguments)]
pub fn emissor(
    pfx: &Path,
    senha: &Segredo,
    ambiente: u8,
    algoritmo: Algoritmo,
    tempo_limite: Duration,
    leiaute: &str,
    folga_relogio_s: u32,
    enderecos: &Enderecos,
    pasta_notas: Option<&Path>,
) -> Result<Arc<dyn Emissor>, Erro> {
    let certificado = abrir(pfx, senha)?;
    emissor_do_certificado(
        certificado,
        ambiente,
        algoritmo,
        tempo_limite,
        leiaute,
        folga_relogio_s,
        enderecos,
        pasta_notas,
    )
}

/// Monta o emissor da Sefin com o certificado aberto. Em producao e com a pasta de notas, a consulta e os eventos de
/// cada nota da pasta vao pelo leiaute em que ela foi emitida ([`EmissorPorLeiaute`]); sem a pasta, ou na producao
/// restrita (um endereco so'), tudo vai pelo `leiaute` da configuracao. Com a pasta, a nota que e' do outro ambiente nao
/// vai a rede ([`EmissorDoAmbiente`]).
///
/// # Errors
///
/// Os mesmos de [`cliente`].
#[allow(clippy::too_many_arguments)]
pub fn emissor_do_certificado(
    certificado: Certificado,
    ambiente: u8,
    algoritmo: Algoritmo,
    tempo_limite: Duration,
    leiaute: &str,
    folga_relogio_s: u32,
    enderecos: &Enderecos,
    pasta_notas: Option<&Path>,
) -> Result<Arc<dyn Emissor>, Erro> {
    let pasta = pasta_notas.filter(|p| !p.as_os_str().is_empty());
    let Some(pasta) = pasta.filter(|_| ambiente == 1) else {
        let unico = Arc::new(cliente(
            certificado,
            ambiente,
            algoritmo,
            tempo_limite,
            leiaute,
            folga_relogio_s,
            enderecos,
        )?);
        return Ok(match pasta {
            Some(p) => Arc::new(EmissorDoAmbiente::novo(unico, p.to_path_buf())),
            None => unico,
        });
    };
    let outro_leiaute = if leiaute.trim() == LEIAUTE_NT009 {
        LEIAUTE_AUTO
    } else {
        LEIAUTE_NT009
    };
    let outro = cliente(
        certificado.clone(),
        ambiente,
        algoritmo,
        tempo_limite,
        outro_leiaute,
        folga_relogio_s,
        enderecos,
    )?;
    let padrao = cliente(
        certificado,
        ambiente,
        algoritmo,
        tempo_limite,
        leiaute,
        folga_relogio_s,
        enderecos,
    )?;
    let por_leiaute = EmissorPorLeiaute::novo(
        Arc::new(padrao),
        leiaute,
        Arc::new(outro),
        pasta.to_path_buf(),
    );
    Ok(Arc::new(EmissorDoAmbiente::novo(
        Arc::new(por_leiaute),
        pasta.to_path_buf(),
    )))
}

#[cfg(test)]
mod testes {
    use chrono::Utc;
    use rustnf::assinatura::cert_a1::gerar_teste;

    use super::*;
    use crate::testes_comuns::PastaTemporaria;

    fn pfx_de_teste(pasta: &PastaTemporaria, senha: &str) -> std::path::PathBuf {
        let bytes = gerar_teste(
            "11222333000181",
            "EMPRESA TESTE",
            senha,
            365,
            false,
            false,
            Utc::now(),
        )
        .unwrap();
        let caminho = pasta.caminho().join("teste.pfx");
        std::fs::write(&caminho, bytes).unwrap();
        caminho
    }

    #[test]
    fn abre_com_a_senha_certa_e_recusa_a_errada_sem_vazar() {
        let pasta = PastaTemporaria::nova("cert-abrir");
        let pfx = pfx_de_teste(&pasta, "senha-certa");
        let c = abrir(&pfx, &Segredo::novo("senha-certa".into())).unwrap();
        assert_eq!(c.documento(), "11222333000181");
        let erro = conferir(&pfx, &Segredo::novo("senha-errada".into())).unwrap_err();
        assert_eq!(erro.codigo_saida(), 2);
        assert!(!erro.to_string().contains("senha-errada"));
    }

    fn sefin(texto: &str) -> Sefin {
        crate::config::Config::de_texto(texto).unwrap().sefin
    }

    fn montar(
        pasta: &PastaTemporaria,
        enderecos: &Enderecos,
        ambiente: u8,
        leiaute: &str,
    ) -> Result<(String, String), Erro> {
        let c = abrir(&pfx_de_teste(pasta, "x"), &Segredo::novo("x".into())).unwrap();
        cliente(
            c,
            ambiente,
            Algoritmo::default(),
            Duration::from_secs(5),
            leiaute,
            60,
            enderecos,
        )
        .map(|c| (c.sefin.clone(), c.adn.clone()))
    }

    #[test]
    fn os_enderecos_da_configuracao_trocam_os_oficiais_e_sem_eles_nada_muda() {
        use rustnf::nfse::adn::ADN_RESTRITA;
        use rustnf::nfse::sefin::SEFIN_RESTRITA;
        let pasta = PastaTemporaria::nova("cert-enderecos");
        let padrao = Enderecos::da_config(&sefin("")).unwrap();
        assert_eq!(padrao, Enderecos::default());
        assert_eq!(
            montar(&pasta, &padrao, 2, "auto").unwrap(),
            (SEFIN_RESTRITA.to_string(), ADN_RESTRITA.to_string())
        );
        let e = Enderecos::da_config(&sefin(
            "[sefin.urls]\nsefin = \"http://127.0.0.1:4070/SefinNacional/\"\nadn = \"https://localhost:4071/contribuintes\"\n",
        ))
        .unwrap();
        assert_eq!(
            montar(&pasta, &e, 2, "auto").unwrap(),
            (
                "http://127.0.0.1:4070/SefinNacional".to_string(),
                "https://localhost:4071/contribuintes".to_string()
            )
        );
        // so' o da Sefin: o ADN segue o oficial
        let e = Enderecos::da_config(&sefin("[sefin.urls]\nsefin = \"https://localhost:1/x\"\n"))
            .unwrap();
        assert_eq!(montar(&pasta, &e, 2, "auto").unwrap().1, ADN_RESTRITA);
    }

    #[test]
    fn em_producao_a_nfse_so_vai_a_endereco_do_governo() {
        let pasta = PastaTemporaria::nova("cert-producao");
        for (urls, host) in [
            ("sefin = \"http://127.0.0.1:4070/x\"", "127.0.0.1:4070"),
            ("adn = \"https://localhost/x\"", "localhost"),
        ] {
            let e = Enderecos::da_config(&sefin(&format!("[sefin.urls]\n{urls}\n"))).unwrap();
            for leiaute in ["auto", "nt009"] {
                let erro = montar(&pasta, &e, 1, leiaute).unwrap_err();
                assert_eq!(erro.codigo_saida(), 2);
                let erro = erro.to_string();
                assert!(
                    erro.contains(host) && erro.contains("[sefin.urls]"),
                    "{erro}"
                );
            }
            assert!(montar(&pasta, &e, 2, "auto").is_ok(), "no teste vale");
        }
        // o endereco do governo pode mudar antes de uma versao nova: trocar por ele vale em producao
        let e = Enderecos::da_config(&sefin(
            "[sefin.urls]\nsefin = \"https://nova.nfse.gov.br/x\"\n",
        ))
        .unwrap();
        for leiaute in ["auto", "nt009"] {
            assert_eq!(
                montar(&pasta, &e, 1, leiaute).unwrap().0,
                "https://nova.nfse.gov.br/x"
            );
        }
        assert!(montar(&pasta, &Enderecos::default(), 1, "auto").is_ok());
    }

    #[test]
    fn a_raiz_a_mais_e_lida_do_arquivo_e_a_que_falta_nao_cita_o_caminho() {
        let pasta = PastaTemporaria::nova("cert-raiz");
        let arquivo = pasta.caminho().join("raiz.pem");
        let mut s = sefin("");
        s.ca_pem = arquivo.to_string_lossy().into_owned();
        let erro = Enderecos::da_config(&s).unwrap_err().to_string();
        assert_eq!(
            erro,
            "a raiz de confianca ([sefin].ca_pem): arquivo nao encontrado"
        );
        std::fs::write(&arquivo, "PEM").unwrap();
        assert_eq!(
            Enderecos::da_config(&s).unwrap().ca_pem.as_deref(),
            Some(b"PEM".as_slice())
        );
    }

    #[test]
    fn arquivo_ausente_e_ilegivel_dizem_so_o_que_houve() {
        let pasta = PastaTemporaria::nova("cert-ausente");
        let falta = pasta.caminho().join("nao-existe.pfx");
        let erro = abrir(&falta, &Segredo::novo("x".into())).unwrap_err();
        assert_eq!(erro.to_string(), "o certificado: arquivo nao encontrado");
        assert!(!erro.to_string().contains("nao-existe"));
        // uma pasta no lugar do arquivo
        let erro = abrir(pasta.caminho(), &Segredo::novo("x".into())).unwrap_err();
        assert!(matches!(erro, Erro::Entrada(_)));
    }
}
