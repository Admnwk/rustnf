// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A tabela da NCM atualizada pelo portal, por cima da embutida no programa.
//!
//! So' quando a pessoa pede ([`atualizar`]): baixa o download oficial do Portal Unico Siscomex, confere que e' a
//! tabela ([`rustnf::ncm::Tabela::de_json`]) e, se ela for mais nova que a em uso, grava em
//! `<pasta de notas>/tabelas/ncm.json` (gravacao atomica) e a poe em uso no processo
//! ([`rustnf::ncm::usar_mais_nova`]). Parada programada do portal (todo dia, 01:00-03:00), erro de rede ou resposta
//! que nao e' a tabela: nada e' gravado e a tabela de agora continua valendo. Ao carregar a configuracao, quem usa a
//! pasta chama [`carregar_da_pasta`]: a gravada so' vale se for mais nova que a embutida (uma versao nova do programa
//! traz tabela mais nova e a velha da pasta fica de lado).

use std::path::{Path, PathBuf};
use std::time::Duration;

use chrono::NaiveDate;
use rustnf::ncm::{self, Tabela};

use crate::atomico;
use crate::notas::trava::Trava;
use crate::notas::ErroNotas;

/// O download oficial da tabela da NCM (JSON).
pub const URL_NCM: &str =
    "https://portalunico.siscomex.gov.br/classif/api/publico/nomenclatura/download/json";

/// Onde a tabela baixada fica, dentro da pasta de notas.
pub const ARQUIVO: &str = "tabelas/ncm.json";

/// O maior corpo que se le do portal. A tabela inteira tem poucos MB; o teto so' impede ler sem fim.
pub const TETO_DO_CORPO: usize = 64 << 20;

/// Por que a atualizacao nao aconteceu. Em todos os casos a tabela de agora continua valendo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ErroAtualizacao {
    /// A configuracao nao tem pasta de notas: a tabela baixada mora nela.
    SemPasta,
    /// O portal nao respondeu (rede, tempo).
    Rede,
    /// O portal respondeu com este status HTTP.
    Http(u16),
    /// O portal esta na parada programada.
    Indisponivel,
    /// A resposta nao e' a tabela da NCM (ou passou do teto).
    Formato,
    /// Baixou e conferiu, mas nao gravou o arquivo (o motivo do sistema).
    Gravar(String),
    /// A tabela gravada na pasta existe, mas nao abre para leitura (o motivo do sistema).
    Ler(String),
    /// Falha do proprio programa (a tarefa caiu no meio, ou nao ha onde rodar a ida a rede).
    Interno,
}

impl ErroAtualizacao {
    /// Codigo estavel, para JSON e testes.
    #[must_use]
    pub fn codigo(&self) -> &'static str {
        match self {
            Self::SemPasta => "sem_pasta",
            Self::Rede => "rede",
            Self::Http(_) => "http",
            Self::Indisponivel => "indisponivel",
            Self::Formato => "formato",
            Self::Gravar(_) => "gravar",
            Self::Ler(_) => "ler",
            Self::Interno => "interno",
        }
    }

    /// O que dizer a pessoa.
    #[must_use]
    pub fn frase(&self) -> String {
        let fica = "a tabela de agora continua valendo.";
        match self {
            Self::SemPasta => format!(
                "Configure a pasta de notas: a tabela baixada fica nela ({ARQUIVO}). Até lá, {fica}"
            ),
            Self::Rede => format!(
                "Não alcançou o Portal Único Siscomex. Confira a internet e tente de novo; {fica}"
            ),
            Self::Http(s) => format!("O Portal Único recusou o pedido (HTTP {s}); {fica}"),
            Self::Indisponivel => format!(
                "O Portal Único está na parada programada (todo dia, das 01:00 às 03:00). Tente depois; {fica}"
            ),
            Self::Formato => format!(
                "O Portal Único respondeu algo que não é a tabela da NCM; {fica}"
            ),
            Self::Gravar(m) => format!("Baixou a tabela, mas não conseguiu gravar na pasta de notas ({m}); {fica}"),
            Self::Interno => format!("Falha interna do programa ao atualizar a tabela da NCM; {fica}"),
            Self::Ler(m) => format!(
                "Não conseguiu ler a tabela da NCM gravada na pasta de notas ({ARQUIVO}: {m}); {fica}"
            ),
        }
    }
}

impl std::fmt::Display for ErroAtualizacao {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.frase())
    }
}

impl std::error::Error for ErroAtualizacao {}

/// O que a atualizacao fez.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Atualizacao {
    /// A tabela do portal era mais nova: foi gravada e esta em uso.
    Atualizada {
        /// A data da tabela que estava em uso.
        de: Option<NaiveDate>,
        /// A data da nova.
        para: NaiveDate,
        /// O ato da nova (`Resolucao Gecex n ...`).
        ato: String,
        /// Quantos NCM de 8 digitos ela tem.
        folhas: usize,
    },
    /// A do portal nao e' mais nova que a em uso: nada foi gravado.
    JaEmDia {
        /// A data da tabela em uso.
        vigente: Option<NaiveDate>,
    },
}

fn data(d: Option<NaiveDate>) -> String {
    d.map_or_else(|| "sem data".into(), |d| d.format("%d/%m/%Y").to_string())
}

impl Atualizacao {
    /// O que dizer a pessoa.
    #[must_use]
    pub fn frase(&self) -> String {
        match self {
            Self::Atualizada {
                de,
                para,
                ato,
                folhas,
            } => format!(
                "Tabela da NCM atualizada: vigente em {} ({ato}), {folhas} códigos de 8 dígitos. A de antes era de {}.",
                para.format("%d/%m/%Y"),
                data(*de)
            ),
            Self::JaEmDia { vigente } => format!(
                "A tabela da NCM já está em dia (vigente em {}): o portal não tem uma mais nova.",
                data(*vigente)
            ),
        }
    }
}

/// O arquivo da tabela baixada na `pasta` de notas.
#[must_use]
pub fn caminho(pasta: &Path) -> PathBuf {
    pasta.join(ARQUIVO)
}

/// Le a tabela gravada na `pasta` de notas (se houver) e a poe em uso se for mais nova que a em uso. Pasta vazia ou sem
/// o arquivo: `Ok(false)`, fica a de agora.
///
/// # Errors
///
/// [`ErroAtualizacao::Formato`] se o arquivo existe e nao e' a tabela; [`ErroAtualizacao::Ler`] se nao abre (o motivo
/// do sistema). Em ambos, a de agora continua em uso.
pub fn carregar_da_pasta(pasta: &str) -> Result<bool, ErroAtualizacao> {
    if pasta.trim().is_empty() {
        return Ok(false);
    }
    let arquivo = caminho(Path::new(pasta.trim()));
    let bytes = match std::fs::read(&arquivo) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(e) => return Err(ErroAtualizacao::Ler(e.kind().to_string())),
    };
    let t = Tabela::de_json(&bytes).map_err(|_| ErroAtualizacao::Formato)?;
    Ok(ncm::usar_mais_nova(t))
}

/// Confere `bytes` (o download) e decide: mais nova que a em uso (`atual`) = a tabela lida; senao `None`.
///
/// # Errors
///
/// [`ErroAtualizacao::Indisponivel`] (a pagina de parada programada) ou [`ErroAtualizacao::Formato`], inclusive a
/// tabela sem a data ("Vigente em") legivel: sem ela nao ha como saber se e' mais nova, e "em dia" seria engano.
pub fn conferir(bytes: &[u8], atual: Option<NaiveDate>) -> Result<Option<Tabela>, ErroAtualizacao> {
    let t = Tabela::de_json(bytes).map_err(|e| match e.codigo {
        "indisponivel" => ErroAtualizacao::Indisponivel,
        _ => ErroAtualizacao::Formato,
    })?;
    if t.vigente_em().is_none() {
        return Err(ErroAtualizacao::Formato);
    }
    Ok(t.mais_nova_que(atual).then_some(t))
}

/// Instala o download `bytes` na `pasta` de notas: confere, e so' a tabela mais nova que a em uso e' gravada (atomica)
/// e posta em uso.
///
/// # Errors
///
/// Os de [`conferir`], [`ErroAtualizacao::SemPasta`] e [`ErroAtualizacao::Gravar`].
pub fn instalar(pasta: &str, bytes: &[u8]) -> Result<Atualizacao, ErroAtualizacao> {
    if pasta.trim().is_empty() {
        return Err(ErroAtualizacao::SemPasta);
    }
    // uma instalacao por vez na pasta, tambem entre processos (a janela e a linha de comando): conferir o disco, gravar
    // e por em uso andam juntos sob a trava da pasta de notas
    let raiz = Path::new(pasta.trim());
    std::fs::create_dir_all(raiz).map_err(|e| ErroAtualizacao::Gravar(e.kind().to_string()))?;
    let _trava = Trava::obter(raiz).map_err(|e| {
        ErroAtualizacao::Gravar(match e {
            ErroNotas::Bloqueada => "a pasta está em uso por outro programa; tente de novo".into(),
            _ => "a trava da pasta não abre".into(),
        })
    })?;
    let de = ncm::tabela().vigente_em();
    let Some(t) = conferir(bytes, de)? else {
        return Ok(Atualizacao::JaEmDia { vigente: de });
    };
    let arquivo = caminho(raiz);
    // outro processo (a janela e a linha de comando na mesma pasta) pode ter gravado uma igual ou mais nova depois que
    // este carregou a dele: ela fica e passa a valer aqui tambem. A gravada estragada e' trocada pela nova
    match std::fs::read(&arquivo) {
        Ok(b) => {
            if let Ok(gravada) = Tabela::de_json(&b) {
                if !t.mais_nova_que(gravada.vigente_em()) {
                    ncm::usar_mais_nova(gravada);
                    return Ok(Atualizacao::JaEmDia {
                        vigente: ncm::tabela().vigente_em(),
                    });
                }
            }
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(ErroAtualizacao::Ler(e.kind().to_string())),
    }
    // `conferir` ja' recusou a tabela sem data
    let Some(para) = t.vigente_em() else {
        return Err(ErroAtualizacao::Formato);
    };
    atomico::gravar(&arquivo, bytes).map_err(|e| ErroAtualizacao::Gravar(e.kind().to_string()))?;
    let (ato, folhas) = (t.ato().to_string(), t.folhas());
    if !ncm::usar_mais_nova(t) {
        // quem chama `rustnf::ncm::usar_mais_nova` direto pos uma igual ou mais nova no meio: ela ja' serve
        return Ok(Atualizacao::JaEmDia {
            vigente: ncm::tabela().vigente_em(),
        });
    }
    Ok(Atualizacao::Atualizada {
        de,
        para,
        ato,
        folhas,
    })
}

/// Baixa o JSON da tabela de `url`. Precisa de um runtime do tokio. Redirecionamento nao e' seguido e o corpo tem teto.
///
/// # Errors
///
/// [`ErroAtualizacao::Rede`], [`ErroAtualizacao::Http`] ou [`ErroAtualizacao::Formato`] (corpo acima do teto).
pub async fn baixar(url: &str, tempo_limite: Duration) -> Result<Vec<u8>, ErroAtualizacao> {
    baixar_ate(url, tempo_limite, TETO_DO_CORPO).await
}

/// [`baixar`] com o `teto` do corpo dado (os testes usam um pequeno).
async fn baixar_ate(
    url: &str,
    tempo_limite: Duration,
    teto: usize,
) -> Result<Vec<u8>, ErroAtualizacao> {
    // o proxy do sistema continua valendo: quem esta atras de um proxy na empresa precisa dele para sair
    let cliente = reqwest::Client::builder()
        .timeout(tempo_limite)
        .redirect(reqwest::redirect::Policy::none())
        .user_agent(concat!("rustnf/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|_| ErroAtualizacao::Rede)?;
    let mut r = cliente
        .get(url)
        .header("Accept", "application/json")
        .send()
        .await
        .map_err(|_| ErroAtualizacao::Rede)?;
    let status = r.status().as_u16();
    if status != 200 {
        return Err(ErroAtualizacao::Http(status));
    }
    if r.content_length().is_some_and(|n| n > teto as u64) {
        return Err(ErroAtualizacao::Formato);
    }
    let mut corpo = Vec::new();
    while let Some(pedaco) = r.chunk().await.map_err(|_| ErroAtualizacao::Rede)? {
        if corpo.len() + pedaco.len() > teto {
            return Err(ErroAtualizacao::Formato);
        }
        corpo.extend_from_slice(&pedaco);
    }
    Ok(corpo)
}

/// Baixa de `url` e instala na `pasta` de notas ([`baixar`] + [`instalar`]). Sem pasta, recusa antes de ir a rede.
///
/// # Errors
///
/// Os de [`baixar`] e [`instalar`].
pub async fn atualizar(
    pasta: &str,
    url: &str,
    tempo_limite: Duration,
) -> Result<Atualizacao, ErroAtualizacao> {
    if pasta.trim().is_empty() {
        return Err(ErroAtualizacao::SemPasta);
    }
    let bytes = baixar(url, tempo_limite).await?;
    // a instalacao le e grava arquivo e espera a trava da pasta (ate' uns 5 s): fora das threads do runtime
    let pasta = pasta.to_string();
    tokio::task::spawn_blocking(move || instalar(&pasta, &bytes))
        .await
        .map_err(|_| ErroAtualizacao::Interno)?
}

#[cfg(test)]
mod testes {
    use std::io::{Read, Write};
    use std::net::TcpListener;

    use super::*;

    fn servidor(resposta: Vec<u8>) -> String {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let endereco = format!("http://{}", l.local_addr().unwrap());
        std::thread::spawn(move || {
            let Ok((mut s, _)) = l.accept() else { return };
            let mut buf = [0u8; 2048];
            let _ = s.read(&mut buf);
            let _ = s.write_all(&resposta);
        });
        endereco
    }

    fn http(status: &str, extra: &str, corpo: &[u8]) -> Vec<u8> {
        let mut r = format!(
            "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n{extra}\r\n",
            corpo.len()
        )
        .into_bytes();
        r.extend_from_slice(corpo);
        r
    }

    fn rodar<F: std::future::Future>(f: F) -> F::Output {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(f)
    }

    fn tabela_json(vigente: &str) -> Vec<u8> {
        format!(
            r#"{{"Data_Ultima_Atualizacao_NCM":"{vigente}","Ato":"Resolucao Gecex n 1/2020","Nomenclaturas":[{{"Codigo":"0101.21.00","Descricao":"-- Reprodutores","Data_Inicio":"01/01/2020","Data_Fim":"31/12/9999"}}]}}"#
        )
        .into_bytes()
    }

    fn dia(a: i32, m: u32, d: u32) -> Option<NaiveDate> {
        NaiveDate::from_ymd_opt(a, m, d)
    }

    #[test]
    fn baixa_o_corpo_e_recusa_status_redirecionamento_teto_e_rede() {
        let corpo = tabela_json("Vigente em 01/01/2020");
        let url = servidor(http("200 OK", "", &corpo));
        assert_eq!(rodar(baixar(&url, Duration::from_secs(5))).unwrap(), corpo);
        let url = servidor(http("503 Service Unavailable", "", b""));
        assert_eq!(
            rodar(baixar(&url, Duration::from_secs(5))),
            Err(ErroAtualizacao::Http(503))
        );
        let outro = servidor(http("200 OK", "", &corpo));
        let url = servidor(http("302 Found", &format!("Location: {outro}\r\n"), b""));
        assert_eq!(
            rodar(baixar(&url, Duration::from_secs(5))),
            Err(ErroAtualizacao::Http(302))
        );
        let url = servidor(
            format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                TETO_DO_CORPO + 1
            )
            .into_bytes(),
        );
        assert_eq!(
            rodar(baixar(&url, Duration::from_secs(5))),
            Err(ErroAtualizacao::Formato)
        );
        // sem Content-Length (fecha a conexao no fim): o teto vale na leitura; no teto, passa
        let sem_tamanho = |n: usize| {
            let mut r = b"HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n".to_vec();
            r.extend(std::iter::repeat_n(b'x', n));
            servidor(r)
        };
        assert_eq!(
            rodar(baixar_ate(&sem_tamanho(101), Duration::from_secs(5), 100)),
            Err(ErroAtualizacao::Formato)
        );
        assert_eq!(
            rodar(baixar_ate(&sem_tamanho(100), Duration::from_secs(5), 100)).map(|b| b.len()),
            Ok(100)
        );
        assert_eq!(
            rodar(baixar("http://127.0.0.1:9", Duration::from_secs(5))),
            Err(ErroAtualizacao::Rede)
        );
    }

    #[test]
    fn conferir_so_aceita_a_tabela_mais_nova() {
        let atual = dia(2026, 12, 20);
        let nova = conferir(&tabela_json("Vigente em 01/03/2027"), atual)
            .unwrap()
            .expect("mais nova");
        assert_eq!(nova.vigente_em(), dia(2027, 3, 1));
        assert!(conferir(&tabela_json("Vigente em 20/12/2026"), atual)
            .unwrap()
            .is_none());
        assert!(conferir(&tabela_json("Vigente em 01/01/2020"), atual)
            .unwrap()
            .is_none());
        // sem data legivel nao e' "em dia": e' resposta que nao serve
        assert_eq!(
            conferir(&tabela_json("sem data"), atual).err(),
            Some(ErroAtualizacao::Formato)
        );
        assert_eq!(
            conferir(&tabela_json("sem data"), None).err(),
            Some(ErroAtualizacao::Formato)
        );
        assert!(conferir(&tabela_json("Vigente em 01/01/2020"), None)
            .unwrap()
            .is_some());
        assert_eq!(
            conferir(br#"{"code":"PUCX-ER0014","message":"parada"}"#, atual).err(),
            Some(ErroAtualizacao::Indisponivel)
        );
        assert_eq!(
            conferir(b"<html>erro</html>", atual).err(),
            Some(ErroAtualizacao::Formato)
        );
    }

    /// Sem trocar a tabela do processo (os outros testes deste binario usam a embutida): a mais velha nao grava nada,
    /// sem pasta recusa antes da rede, arquivo ilegivel na pasta e' erro e a ausencia nao.
    #[test]
    fn instalar_a_mais_velha_nao_grava_e_sem_pasta_nao_vai_a_rede() {
        let pasta = std::env::temp_dir().join(format!("rustnf-ncm-velha-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&pasta);
        let p = pasta.to_string_lossy().to_string();
        let r = instalar(&p, &tabela_json("Vigente em 01/01/2020")).unwrap();
        assert_eq!(
            r,
            Atualizacao::JaEmDia {
                vigente: ncm::embutida().vigente_em()
            }
        );
        assert!(r
            .frase()
            .starts_with("A tabela da NCM já está em dia (vigente em "));
        assert!(!caminho(&pasta).exists());
        assert_eq!(instalar("  ", b"{}"), Err(ErroAtualizacao::SemPasta));
        // a url nao responde: sem pasta, o erro e' o da pasta (nao tentou a rede)
        assert_eq!(
            rodar(atualizar("", "http://127.0.0.1:9", Duration::from_secs(5))),
            Err(ErroAtualizacao::SemPasta)
        );
        assert_eq!(carregar_da_pasta(""), Ok(false));
        assert_eq!(carregar_da_pasta(&p), Ok(false));
        atomico::gravar(&caminho(&pasta), b"nao e' a tabela").unwrap();
        assert_eq!(carregar_da_pasta(&p), Err(ErroAtualizacao::Formato));
        // o arquivo que nao abre (uma pasta no lugar dele) e' erro de leitura, nao de gravacao; instalar tambem para
        std::fs::remove_file(caminho(&pasta)).unwrap();
        std::fs::create_dir_all(caminho(&pasta)).unwrap();
        assert_eq!(carregar_da_pasta(&p).map_err(|e| e.codigo()), Err("ler"));
        assert_eq!(
            instalar(&p, &tabela_json("Vigente em 01/01/2999")).map_err(|e| e.codigo()),
            Err("ler")
        );
        assert!(std::ptr::eq(ncm::tabela(), ncm::embutida()));
        std::fs::remove_dir_all(caminho(&pasta)).unwrap();
        // a pasta travada por outro (outro processo, na vida real) espera a vez e, sem ela, nao grava nada
        let trava = Trava::obter(&pasta).unwrap();
        let r = instalar(&p, &tabela_json("Vigente em 01/01/2999"));
        drop(trava);
        assert_eq!(
            r,
            Err(ErroAtualizacao::Gravar(
                "a pasta está em uso por outro programa; tente de novo".into()
            ))
        );
        assert!(!caminho(&pasta).exists());
        assert!(std::ptr::eq(ncm::tabela(), ncm::embutida()));
        // pela rede, a espera da trava nao para o runtime: outra tarefa da mesma thread segue andando
        let trava = Trava::obter(&pasta).unwrap();
        let url = servidor(http("200 OK", "", &tabela_json("Vigente em 01/01/2999")));
        let inicio = std::time::Instant::now();
        let (r, andou) = rodar(async {
            tokio::join!(atualizar(&p, &url, Duration::from_secs(5)), async {
                tokio::time::sleep(Duration::from_millis(50)).await;
                inicio.elapsed()
            })
        });
        drop(trava);
        assert_eq!(r.map_err(|e| e.codigo()), Err("gravar"));
        assert!(andou < Duration::from_secs(2), "{andou:?}");
        assert!(std::ptr::eq(ncm::tabela(), ncm::embutida()));
        // a gravada mais velha que a embutida nao entra
        atomico::gravar(&caminho(&pasta), &tabela_json("Vigente em 01/01/2020")).unwrap();
        assert_eq!(carregar_da_pasta(&p), Ok(false));
        assert!(std::ptr::eq(ncm::tabela(), ncm::embutida()));
        let _ = std::fs::remove_dir_all(&pasta);
    }

    #[test]
    fn as_frases_dizem_que_a_de_agora_continua() {
        for e in [
            ErroAtualizacao::SemPasta,
            ErroAtualizacao::Rede,
            ErroAtualizacao::Http(500),
            ErroAtualizacao::Indisponivel,
            ErroAtualizacao::Formato,
            ErroAtualizacao::Gravar("acesso negado".into()),
            ErroAtualizacao::Ler("acesso negado".into()),
            ErroAtualizacao::Interno,
        ] {
            assert!(
                e.frase().ends_with("a tabela de agora continua valendo."),
                "{e:?}"
            );
        }
        assert!(ErroAtualizacao::Indisponivel
            .frase()
            .contains("01:00 às 03:00"));
        let a = Atualizacao::Atualizada {
            de: dia(2026, 12, 20),
            para: dia(2027, 3, 1).unwrap(),
            ato: "Resolucao Gecex n 999/2027".into(),
            folhas: 10_600,
        };
        assert_eq!(
            a.frase(),
            "Tabela da NCM atualizada: vigente em 01/03/2027 (Resolucao Gecex n 999/2027), 10600 códigos de 8 dígitos. \
             A de antes era de 20/12/2026."
        );
    }
}
