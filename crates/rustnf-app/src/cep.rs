// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Busca do endereco pelo CEP, so' quando a pessoa pede (o CEP sai da maquina para um servico de terceiro).
//!
//! Primeiro o ViaCEP; se ele nao responder (rede, tempo, erro do servidor), a BrasilAPI. CEP inexistente no ViaCEP
//! encerra a busca. Os dois devolvem o codigo IBGE do municipio, que a DPS exige.

use std::time::Duration;

use serde_json::Value;

/// Endereco do ViaCEP.
pub const URL_VIACEP: &str = "https://viacep.com.br/ws";
/// Endereco da BrasilAPI (CEP, versao 1).
pub const URL_BRASILAPI: &str = "https://brasilapi.com.br/api/cep/v1";

/// O endereco achado pelo CEP.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnderecoDoCep {
    /// Logradouro (pode vir vazio: CEP geral de municipio).
    pub logradouro: String,
    /// Bairro (pode vir vazio).
    pub bairro: String,
    /// Codigo IBGE do municipio, 7 digitos.
    pub municipio: String,
    /// Nome do municipio.
    pub cidade: String,
    /// UF.
    pub uf: String,
}

/// Por que a busca nao trouxe o endereco.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErroCep {
    /// O texto nao tem 8 digitos.
    Formato,
    /// O CEP nao existe.
    NaoEncontrado,
    /// Nenhum servico respondeu com um endereco legivel.
    Indisponivel,
}

impl std::fmt::Display for ErroCep {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Formato => "cep: informe os 8 digitos",
            Self::NaoEncontrado => "cep: nao encontrado",
            Self::Indisponivel => "cep: servico de busca indisponivel; preencha o endereco a mao",
        })
    }
}

impl std::error::Error for ErroCep {}

/// So' os 8 digitos do CEP digitado (`01001-000` -> `01001000`).
///
/// # Errors
///
/// [`ErroCep::Formato`] se nao sobrarem exatamente 8 digitos.
pub fn cep_limpo(texto: &str) -> Result<String, ErroCep> {
    let digitos: String = texto.chars().filter(char::is_ascii_digit).collect();
    let so_digitos_e_traco = texto
        .chars()
        .all(|c| c.is_ascii_digit() || c == '-' || c == '.' || c.is_whitespace());
    if digitos.len() == 8 && so_digitos_e_traco {
        Ok(digitos)
    } else {
        Err(ErroCep::Formato)
    }
}

/// O texto do campo, aparado e com no maximo [`TETO_DO_CAMPO`] caracteres (o maior campo de endereco do leiaute,
/// `xLgr`, tem 60).
fn texto(v: &Value, chave: &str) -> String {
    v.get(chave)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .trim()
        .chars()
        .take(TETO_DO_CAMPO)
        .collect()
}

/// O teto de caracteres de um campo vindo do servico de CEP.
const TETO_DO_CAMPO: usize = 60;

/// A UF do servico, ou `Indisponivel` se nao sao 2 letras (o servico fora do normal nao preenche o formulario).
fn uf(v: &Value, chave: &str) -> Result<String, ErroCep> {
    let uf = texto(v, chave).to_uppercase();
    if uf.len() == 2 && uf.bytes().all(|b| b.is_ascii_uppercase()) {
        Ok(uf)
    } else {
        Err(ErroCep::Indisponivel)
    }
}

fn ibge_valido(s: &str) -> bool {
    s.len() == 7 && s.chars().all(|c| c.is_ascii_digit())
}

/// Le a resposta do ViaCEP (HTTP 200).
///
/// # Errors
///
/// [`ErroCep::NaoEncontrado`] com `"erro"` na resposta (vem como texto `"true"` ou booleano); [`ErroCep::Indisponivel`]
/// se nao for o JSON esperado ou faltar o codigo IBGE.
pub fn ler_viacep(corpo: &[u8]) -> Result<EnderecoDoCep, ErroCep> {
    let v: Value = serde_json::from_slice(corpo).map_err(|_| ErroCep::Indisponivel)?;
    if v.get("erro")
        .is_some_and(|e| e.as_bool() == Some(true) || e.as_str() == Some("true"))
    {
        return Err(ErroCep::NaoEncontrado);
    }
    let municipio = texto(&v, "ibge");
    if !ibge_valido(&municipio) {
        return Err(ErroCep::Indisponivel);
    }
    Ok(EnderecoDoCep {
        logradouro: texto(&v, "logradouro"),
        bairro: texto(&v, "bairro"),
        municipio,
        cidade: texto(&v, "localidade"),
        uf: uf(&v, "uf")?,
    })
}

/// Le a resposta da BrasilAPI (CEP, versao 1).
///
/// # Errors
///
/// [`ErroCep::NaoEncontrado`] com HTTP 404 (a BrasilAPI nao distingue CEP inexistente de servicos fora do ar);
/// [`ErroCep::Indisponivel`] para o resto.
pub fn ler_brasilapi(status: u16, corpo: &[u8]) -> Result<EnderecoDoCep, ErroCep> {
    if status == 404 {
        return Err(ErroCep::NaoEncontrado);
    }
    if status != 200 {
        return Err(ErroCep::Indisponivel);
    }
    let v: Value = serde_json::from_slice(corpo).map_err(|_| ErroCep::Indisponivel)?;
    let municipio = v.get("ibge").map(|i| texto(i, "city")).unwrap_or_default();
    if !ibge_valido(&municipio) {
        return Err(ErroCep::Indisponivel);
    }
    Ok(EnderecoDoCep {
        logradouro: texto(&v, "street"),
        bairro: texto(&v, "neighborhood"),
        municipio,
        cidade: texto(&v, "city"),
        uf: uf(&v, "state")?,
    })
}

/// O maior corpo de resposta que se le de um servico de CEP. A resposta de verdade tem menos de 1 KiB; o teto so'
/// impede que um servidor fora do normal faca o programa ler sem fim.
const LIMITE_CORPO: usize = 64 * 1024;

async fn pedir(cliente: &reqwest::Client, url: &str) -> Option<(u16, Vec<u8>)> {
    let mut r = cliente.get(url).send().await.ok()?;
    let status = r.status().as_u16();
    if r.content_length().is_some_and(|n| n > LIMITE_CORPO as u64) {
        return None;
    }
    let mut corpo = Vec::new();
    while let Some(pedaco) = r.chunk().await.ok()? {
        if corpo.len() + pedaco.len() > LIMITE_CORPO {
            return None;
        }
        corpo.extend_from_slice(&pedaco);
    }
    Some((status, corpo))
}

/// Busca o endereco do CEP: ViaCEP e, se ele nao responder, BrasilAPI. Precisa de um runtime do tokio.
///
/// "Nao encontrado" so' quando o ViaCEP diz que o CEP nao existe. A BrasilAPI responde 404 tanto para CEP inexistente
/// quanto para os provedores dela fora do ar; com o ViaCEP sem resposta, esse 404 nao confirma nada e vira
/// "indisponivel" (a pessoa preenche o endereco a mao). Redirecionamento nao e' seguido e o corpo tem teto.
///
/// # Errors
///
/// [`ErroCep`]: formato, CEP inexistente ou nenhum servico respondeu.
pub async fn buscar(cep: &str, tempo_limite: Duration) -> Result<EnderecoDoCep, ErroCep> {
    buscar_em(cep, tempo_limite, URL_VIACEP, URL_BRASILAPI).await
}

async fn buscar_em(
    cep: &str,
    tempo_limite: Duration,
    viacep: &str,
    brasilapi: &str,
) -> Result<EnderecoDoCep, ErroCep> {
    let cep = cep_limpo(cep)?;
    // o proxy do sistema continua valendo: quem esta atras de um proxy na empresa precisa dele para sair
    let cliente = reqwest::Client::builder()
        .timeout(tempo_limite)
        .redirect(reqwest::redirect::Policy::none())
        .user_agent(concat!("rustnf/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|_| ErroCep::Indisponivel)?;
    if let Some((200, corpo)) = pedir(&cliente, &format!("{viacep}/{cep}/json/")).await {
        match ler_viacep(&corpo) {
            Ok(e) => return Ok(e),
            Err(ErroCep::NaoEncontrado) => return Err(ErroCep::NaoEncontrado),
            Err(_) => {}
        }
    }
    match pedir(&cliente, &format!("{brasilapi}/{cep}")).await {
        Some((status, corpo)) => match ler_brasilapi(status, &corpo) {
            Err(ErroCep::NaoEncontrado) => Err(ErroCep::Indisponivel),
            outro => outro,
        },
        None => Err(ErroCep::Indisponivel),
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    /// P3 (varredura de 15/12): UF que nao sao 2 letras recusa; campo longo e' cortado.
    #[test]
    fn uf_e_tamanho_dos_campos() {
        let corpo = |uf: &str, rua: &str| {
            format!(
                r#"{{"ibge":"3550308","uf":"{uf}","logradouro":"{rua}","localidade":"Sao Paulo"}}"#
            )
        };
        let e = ler_viacep(corpo("sp", &"R".repeat(200)).as_bytes()).unwrap();
        assert_eq!(e.uf, "SP");
        assert_eq!(e.logradouro.chars().count(), TETO_DO_CAMPO);
        assert_eq!(
            ler_viacep(corpo("XYZ", "Rua").as_bytes()),
            Err(ErroCep::Indisponivel)
        );
    }
    use std::io::{Read, Write};
    use std::net::TcpListener;

    /// Um servidor HTTP local que responde `respostas` em ordem, uma por conexao, e devolve o endereco dele.
    fn servidor(respostas: Vec<Vec<u8>>) -> String {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let endereco = format!("http://{}", l.local_addr().unwrap());
        std::thread::spawn(move || {
            for resposta in respostas {
                let Ok((mut s, _)) = l.accept() else { return };
                let mut buf = [0u8; 2048];
                let _ = s.read(&mut buf);
                let _ = s.write_all(&resposta);
            }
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

    const VIACEP_OK: &[u8] = br#"{"cep":"01001-000","logradouro":"Praca da Se","bairro":"Se","localidade":"Sao Paulo","uf":"SP","ibge":"3550308"}"#;

    /// ViaCEP fora do ar e BrasilAPI com 404: nao se sabe se o CEP existe, entao e' "indisponivel".
    #[test]
    fn brasilapi_404_com_o_viacep_fora_nao_afirma_que_o_cep_nao_existe() {
        let viacep = servidor(vec![http("503 Service Unavailable", "", b"")]);
        let brasilapi = servidor(vec![http("404 Not Found", "", b"{}")]);
        let r = rodar(buscar_em(
            "01001000",
            Duration::from_secs(5),
            &viacep,
            &brasilapi,
        ));
        assert_eq!(r.unwrap_err(), ErroCep::Indisponivel);
        // o ViaCEP dizendo que nao existe continua sendo "nao encontrado"
        let viacep = servidor(vec![http("200 OK", "", br#"{"erro": true}"#)]);
        let r = rodar(buscar_em(
            "99999999",
            Duration::from_secs(5),
            &viacep,
            "http://127.0.0.1:9",
        ));
        assert_eq!(r.unwrap_err(), ErroCep::NaoEncontrado);
    }

    /// Redirecionamento nao e' seguido: o endereco so' vem do servico pedido.
    #[test]
    fn redirecionamento_nao_e_seguido() {
        let outro = servidor(vec![http("200 OK", "", VIACEP_OK)]);
        let viacep = servidor(vec![http(
            "302 Found",
            &format!("Location: {outro}/ws/01001000/json/\r\n"),
            b"",
        )]);
        let brasilapi = servidor(vec![http("500 Internal Server Error", "", b"")]);
        let r = rodar(buscar_em(
            "01001000",
            Duration::from_secs(5),
            &viacep,
            &brasilapi,
        ));
        assert_eq!(r.unwrap_err(), ErroCep::Indisponivel);
    }

    /// Corpo acima do teto nao e' lido; o mesmo corpo pequeno da o endereco.
    #[test]
    fn corpo_acima_do_teto_nao_e_lido() {
        let mut grande = VIACEP_OK[..VIACEP_OK.len() - 1].to_vec();
        grande.extend_from_slice(br#","sobra":""#);
        grande.extend(std::iter::repeat_n(b'x', LIMITE_CORPO));
        grande.extend_from_slice(br#""}"#);
        let viacep = servidor(vec![http("200 OK", "", &grande)]);
        let brasilapi = servidor(vec![http("500 Internal Server Error", "", b"")]);
        let r = rodar(buscar_em(
            "01001000",
            Duration::from_secs(5),
            &viacep,
            &brasilapi,
        ));
        assert_eq!(r.unwrap_err(), ErroCep::Indisponivel);
        // sem Content-Length (corpo ate a conexao fechar): o teto vale na leitura
        let mut sem_tamanho =
            b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nConnection: close\r\n\r\n"
                .to_vec();
        sem_tamanho.extend_from_slice(&grande);
        let viacep = servidor(vec![sem_tamanho]);
        let brasilapi = servidor(vec![http("500 Internal Server Error", "", b"")]);
        let r = rodar(buscar_em(
            "01001000",
            Duration::from_secs(5),
            &viacep,
            &brasilapi,
        ));
        assert_eq!(r.unwrap_err(), ErroCep::Indisponivel);
        let viacep = servidor(vec![http("200 OK", "", VIACEP_OK)]);
        let r = rodar(buscar_em(
            "01001000",
            Duration::from_secs(5),
            &viacep,
            "http://127.0.0.1:9",
        ));
        assert_eq!(r.unwrap().municipio, "3550308");
    }

    #[test]
    fn cep_digitado_com_ou_sem_mascara() {
        assert_eq!(cep_limpo("01001-000").unwrap(), "01001000");
        assert_eq!(cep_limpo(" 01001000 ").unwrap(), "01001000");
        assert_eq!(cep_limpo("01.001-000").unwrap(), "01001000");
        assert_eq!(cep_limpo("0100100").unwrap_err(), ErroCep::Formato);
        assert_eq!(cep_limpo("01001000a").unwrap_err(), ErroCep::Formato);
        assert_eq!(cep_limpo("").unwrap_err(), ErroCep::Formato);
    }

    #[test]
    fn resposta_do_viacep() {
        let ok = br#"{"cep":"01001-000","logradouro":"Praca da Se","complemento":"lado impar","bairro":"Se","localidade":"Sao Paulo","uf":"SP","ibge":"3550308","gia":"1004","ddd":"11","siafi":"7107"}"#;
        let e = ler_viacep(ok).unwrap();
        assert_eq!(e.logradouro, "Praca da Se");
        assert_eq!(e.bairro, "Se");
        assert_eq!(e.municipio, "3550308");
        assert_eq!((e.cidade.as_str(), e.uf.as_str()), ("Sao Paulo", "SP"));
        // CEP inexistente: o ViaCEP responde 200 com "erro" em texto ou booleano
        assert_eq!(
            ler_viacep(br#"{"erro":"true"}"#).unwrap_err(),
            ErroCep::NaoEncontrado
        );
        assert_eq!(
            ler_viacep(br#"{"erro":true}"#).unwrap_err(),
            ErroCep::NaoEncontrado
        );
        // sem IBGE ou fora do formato: indisponivel (tenta o outro servico)
        assert_eq!(
            ler_viacep(br#"{"cep":"x","ibge":""}"#).unwrap_err(),
            ErroCep::Indisponivel
        );
        assert_eq!(ler_viacep(b"<html>").unwrap_err(), ErroCep::Indisponivel);
    }

    #[test]
    fn resposta_da_brasilapi() {
        let ok = br#"{"cep":"01001000","state":"SP","city":"Sao Paulo","neighborhood":"Se","street":"Praca da Se","service":"viacep","ibge":{"city":"3550308","state":"35"}}"#;
        let e = ler_brasilapi(200, ok).unwrap();
        assert_eq!(e.municipio, "3550308");
        assert_eq!(e.logradouro, "Praca da Se");
        assert_eq!(e.uf, "SP");
        assert_eq!(
            ler_brasilapi(404, br#"{"message":"x","type":"service_error"}"#).unwrap_err(),
            ErroCep::NaoEncontrado
        );
        assert_eq!(ler_brasilapi(500, b"").unwrap_err(), ErroCep::Indisponivel);
        assert_eq!(
            ler_brasilapi(200, br#"{"city":"x"}"#).unwrap_err(),
            ErroCep::Indisponivel
        );
    }

    /// Chama os servicos de verdade (rede): so' a mao, `cargo test -p rustnf-app --lib cep -- --ignored`.
    #[test]
    #[ignore = "usa a rede"]
    fn busca_de_verdade_de_um_cep_publico() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let e = rt
            .block_on(buscar("01001-000", Duration::from_secs(10)))
            .unwrap();
        assert_eq!(e.municipio, "3550308");
        assert_eq!(e.uf, "SP");
        assert_eq!(
            rt.block_on(buscar("99999999", Duration::from_secs(10)))
                .unwrap_err(),
            ErroCep::NaoEncontrado
        );
    }
}
