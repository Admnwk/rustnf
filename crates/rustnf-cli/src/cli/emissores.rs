// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `rustnf serve --emissores PASTA`: le uma subpasta por emissor e monta o [`Estado`] de cada um.
//!
//! O nome da subpasta e' o apelido. Dentro dela, o `rustnf.toml` de sempre, com os caminhos (certificado, pasta de notas,
//! raiz de confianca) relativos a ela. Os segredos vem do ambiente, com o apelido no nome da variavel ([`variavel`]).
//!
//! O emissor com defeito fica fora do ar com o motivo no stderr e em `GET /emissores`, e os outros sobem. O que mistura dois
//! emissores (a mesma pasta de notas, a mesma empresa no mesmo ambiente, o mesmo token) tira os DOIS do ar: escolher um deles
//! seria adivinhar qual tem a numeracao certa.

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsString;
use std::path::{Path, PathBuf};

use rustnf::reforma::calendario::INICIO_COBRANCA_PADRAO;
use rustnf_app::cofre::{chave_do_certificado, Cofre};
use rustnf_app::config::{Config as Arquivo, Efetiva, VARIAVEIS, VARIAVEL_CONFIG};

use super::servir::{ajustes, estado_com_emissao, Certificado};
use super::{configuracao, ArgSenha, ArgServe};
use crate::acesso::Tokens;
use crate::erro::Erro;
use crate::http::{Emissores, Estado, Token};

/// O arquivo de configuracao de cada emissor, na subpasta dele.
const ARQUIVO: &str = "rustnf.toml";

/// O comeco do nome das variaveis de um emissor.
const PREFIXO: &str = "RUSTNF_EMISSOR_";

/// Teto do apelido, em caracteres.
const APELIDO_MAXIMO: usize = 40;

/// As variaveis `RUSTNF_*` que valem com varios emissores: as do servidor, e a data nacional do inicio da cobranca. As outras
/// passariam por cima do arquivo de TODOS (uma pasta de notas, um certificado e uma serie para todo mundo).
const DO_SERVIDOR: [&str; 6] = [
    "RUSTNF_ENDERECO",
    "RUSTNF_PORTA",
    "RUSTNF_LIMITE_CORPO",
    "RUSTNF_TEMPO_LIMITE",
    "RUSTNF_ORIGENS_PERMITIDAS",
    "RUSTNF_INICIO_COBRANCA",
];

/// O ambiente do processo, so' com as variaveis do servidor.
fn ambiente_do_servidor(nome: &str) -> Option<OsString> {
    DO_SERVIDOR
        .contains(&nome)
        .then(|| std::env::var_os(nome))
        .flatten()
}

/// A configuracao que nao e' de emissor nenhum: endereco, porta e origens, das opcoes, do ambiente ou do padrao.
pub(super) fn do_servidor() -> Result<Efetiva, Erro> {
    Ok(Efetiva::de(
        Arquivo::default(),
        None,
        &ambiente_do_servidor,
    )?)
}

/// O nome da variavel de ambiente de um segredo do emissor: `joao-silva` e `SENHA` = `RUSTNF_EMISSOR_JOAO_SILVA_SENHA`.
fn variavel(apelido: &str, segredo: &str) -> String {
    format!("{PREFIXO}{}_{segredo}", na_variavel(apelido))
}

/// O apelido como ele sai no nome da variavel.
fn na_variavel(apelido: &str) -> String {
    apelido.to_ascii_uppercase().replace('-', "_")
}

/// A variavel existe e nao esta vazia?
fn definida(nome: &str) -> bool {
    std::env::var_os(nome).is_some_and(|v| !v.is_empty())
}

/// O apelido vai no endereco e no nome das variaveis: letra minuscula, numero e hifen, sem hifen nas pontas. Sem maiuscula
/// nem sublinhado, dois apelidos nunca dao a mesma variavel.
fn conferir_apelido(apelido: &str) -> Result<(), Erro> {
    let letras = apelido
        .bytes()
        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
    if letras
        && !apelido.is_empty()
        && apelido.len() <= APELIDO_MAXIMO
        && !apelido.starts_with('-')
        && !apelido.ends_with('-')
    {
        return Ok(());
    }
    Err(Erro::Uso(format!(
        "o nome da subpasta e' o apelido no endereco: use letras minusculas sem acento, numeros e hifen, ate {APELIDO_MAXIMO} caracteres"
    )))
}

/// Um emissor com a configuracao lida e a pasta de notas aberta, antes dos segredos.
struct Lido {
    efetiva: Efetiva,
    /// CNPJ ou CPF do `[emitente]`.
    documento: String,
    /// A pasta de notas, no caminho real (para achar a repetida).
    notas: PathBuf,
    /// Os `(modelo, ambiente)` que ele numera.
    numera: Vec<(&'static str, String)>,
}

/// Troca o caminho relativo pelo da subpasta do emissor; o absoluto e o vazio ficam.
fn na_subpasta(base: &Path, campo: &mut String) -> Result<(), Erro> {
    if !campo.is_empty() {
        *campo = base
            .join(&*campo)
            .into_os_string()
            .into_string()
            .map_err(|_| Erro::Uso("o caminho da pasta dos emissores nao e' UTF-8".into()))?;
    }
    Ok(())
}

/// O endereco e a porta sao do servidor: os do arquivo de um emissor nao valem, e ele diz.
fn avisar_da_escuta(apelido: &str, e: &Efetiva) {
    let (s, padrao) = (&e.config.servidor, Arquivo::default().servidor);
    let endereco = s.endereco != padrao.endereco && !e.por_variavel("RUSTNF_ENDERECO");
    let porta = s.porta != padrao.porta && !e.por_variavel("RUSTNF_PORTA");
    if endereco || porta {
        eprintln!(
            "rustnf: AVISO: o [servidor].endereco e a porta do emissor {apelido} nao valem com --emissores: use --endereco e --porta"
        );
    }
}

fn ler(apelido: &str, base: &Path) -> Result<Lido, Erro> {
    conferir_apelido(apelido)?;
    let mut efetiva = Efetiva::carregar_com(Some(&base.join(ARQUIVO)), &ambiente_do_servidor)?;
    avisar_da_escuta(apelido, &efetiva);
    let c = &mut efetiva.config;
    let documento = if c.emitente.cnpj.is_empty() {
        c.emitente.cpf.clone()
    } else {
        c.emitente.cnpj.clone()
    };
    if documento.is_empty() {
        return Err(Erro::Uso(
            "falta o [emitente].cnpj (ou cpf) no arquivo de configuracao".into(),
        ));
    }
    if c.sefin.pfx.is_empty() {
        return Err(Erro::Uso(
            "falta o [sefin].pfx no arquivo de configuracao".into(),
        ));
    }
    if c.notas.pasta.is_empty() {
        return Err(Erro::Uso(
            "falta a [notas].pasta no arquivo de configuracao: a numeracao de cada emissor mora nela"
                .into(),
        ));
    }
    if c.stripe.modo().is_some() {
        return Err(Erro::Uso(
            "o [stripe] ainda nao funciona com varios emissores: atenda este num `rustnf serve` so' dele"
                .into(),
        ));
    }
    for campo in [
        &mut c.sefin.pfx,
        &mut c.sefin.ca_pem,
        &mut c.nfe.ca_pem,
        &mut c.notas.pasta,
    ] {
        na_subpasta(base, campo)?;
    }
    let mut numera = vec![("nfse", c.sefin.ambiente.clone())];
    if !c.nfe.uf.is_empty() {
        numera.push(("nfe", c.nfe.ambiente.clone()));
        numera.push(("nfce", c.nfce.ambiente.clone()));
    }
    configuracao::notas_da(&efetiva)?;
    let notas = std::fs::canonicalize(&efetiva.config.notas.pasta)
        .map_err(|_| Erro::Entrada("nao foi possivel abrir a pasta de notas".into()))?;
    Ok(Lido {
        efetiva,
        documento,
        notas,
        numera,
    })
}

/// Por que `a` e `b` nao podem atender juntos, se nao podem.
fn conflito(a: &Lido, b: &Lido) -> Option<&'static str> {
    if a.notas.starts_with(&b.notas) || b.notas.starts_with(&a.notas) {
        return Some("a mesma pasta de notas, ou uma dentro da outra");
    }
    if a.documento == b.documento && a.numera.iter().any(|n| b.numera.contains(n)) {
        return Some(
            "o mesmo CNPJ ou CPF no mesmo ambiente, e a numeracao sairia dobrada: junte num emissor so' e mande a `serie` no pedido",
        );
    }
    None
}

/// Tira de `lidos` todo par que nao pode atender junto, com o motivo nos dois.
fn separar(lidos: &mut BTreeMap<String, Lido>, fora: &mut BTreeMap<String, Erro>) {
    let mut motivos: BTreeMap<String, String> = BTreeMap::new();
    for (apelido, a) in &*lidos {
        let achado = lidos
            .iter()
            .filter(|(outro, _)| *outro != apelido)
            .find_map(|(outro, b)| Some((outro, conflito(a, b)?)));
        if let Some((outro, motivo)) = achado {
            motivos.insert(apelido.clone(), format!("tem com {outro} {motivo}"));
        }
    }
    for (apelido, motivo) in motivos {
        lidos.remove(&apelido);
        fora.insert(apelido, Erro::Uso(motivo));
    }
}

/// Todo token de emissor que o ambiente define, com o apelido como ele sai no nome da variavel. Vale tambem o do emissor que
/// nao subiu e o da subpasta que ja' saiu: quem tem esse token nao pode abrir a empresa de outro.
fn tokens_do_ambiente() -> Vec<(String, Token)> {
    std::env::vars_os()
        .filter_map(|(nome, valor)| {
            let nome = nome.to_str()?.to_ascii_uppercase();
            let resto = nome.strip_prefix(PREFIXO)?;
            let apelido = ["_TOKEN_PREPARAR", "_TOKEN_LEITURA", "_TOKEN"]
                .into_iter()
                .find_map(|fim| resto.strip_suffix(fim))?;
            // o que nao serve de token (curto) nao abre nada, e nao ha com o que comparar
            let token = Token::novo(valor.into_string().ok()?).ok()?;
            Some((apelido.to_string(), token))
        })
        .collect()
}

fn token(nome: &str) -> Result<Token, Erro> {
    let valor = std::env::var(nome)
        .ok()
        .filter(|v| !v.is_empty())
        .ok_or_else(|| {
            Erro::Uso(format!(
                "a variavel de ambiente {nome}, do token, nao esta definida ou esta vazia"
            ))
        })?;
    Token::novo(valor).map_err(|e| Erro::Uso(format!("a variavel {nome}: {e}")))
}

fn tokens(apelido: &str) -> Result<Tokens, Erro> {
    let opcional = |segredo: &str| {
        let nome = variavel(apelido, segredo);
        definida(&nome).then(|| token(&nome)).transpose()
    };
    Tokens::com(
        token(&variavel(apelido, "TOKEN"))?,
        opcional("TOKEN_PREPARAR")?,
        opcional("TOKEN_LEITURA")?,
    )
}

/// A senha do certificado: a variavel do emissor ou, sem ela, o cofre do sistema.
fn senha(apelido: &str, e: &Efetiva, cofre: &dyn Cofre) -> Result<ArgSenha, Erro> {
    let nome = variavel(apelido, "SENHA");
    let da_variavel = definida(&nome);
    if !da_variavel {
        let guardada = chave_do_certificado(&e.config.emitente, &e.config.sefin.pfx)
            .and_then(|chave| cofre.ler(&chave).ok().flatten());
        if guardada.is_none() {
            return Err(Erro::Uso(format!(
                "sem a senha do certificado: defina a variavel de ambiente {nome} (ou, no Windows, guarde-a com `rustnf senha guardar`)"
            )));
        }
    }
    Ok(ArgSenha {
        senha_env: da_variavel.then_some(nome),
        senha_stdin: false,
    })
}

fn estado(
    args: &ArgServe,
    apelido: &str,
    lido: &Lido,
    tokens: Tokens,
    cofre: &dyn Cofre,
) -> Result<Estado, Erro> {
    let e = &lido.efetiva;
    let senha = senha(apelido, e, cofre)?;
    let estado = estado_com_emissao(
        e,
        cofre,
        ajustes(args, e),
        &Certificado {
            pfx: None,
            senha: &senha,
            ambiente: None,
            assinatura: None,
            stdin_ocupado: true,
        },
        Some(tokens),
    )?;
    if let Some(c) = &estado.certificado {
        if !c.assina_por(&lido.documento) {
            return Err(Erro::Uso(
                "o certificado e' de outro documento, e nao do [emitente]: toda nota assinada com ele voltaria recusada"
                    .into(),
            ));
        }
    }
    Ok(estado)
}

/// O que so' faz sentido para um emissor, na linha de comando ou no ambiente: recusado, e nao ignorado.
fn recusar_o_que_e_de_um_so(args: &ArgServe, config: Option<&Path>) -> Result<(), Erro> {
    if !args.emissao.permitir_emissao {
        return Err(Erro::Uso("--emissores exige --permitir-emissao".into()));
    }
    let opcoes = [
        ("--config", config.is_some()),
        ("--pfx", args.emissao.pfx.is_some()),
        ("--senha-env", args.emissao.senha.senha_env.is_some()),
        ("--senha-stdin", args.emissao.senha.senha_stdin),
        ("--ambiente", args.emissao.ambiente.is_some()),
        ("--assinatura", args.emissao.assinatura.is_some()),
        ("--token-env", args.token_env.is_some()),
        ("--token-preparar-env", args.token_preparar_env.is_some()),
        ("--token-leitura-env", args.token_leitura_env.is_some()),
        ("--stripe-segredo-env", args.stripe_segredo_env.is_some()),
        ("--stripe-chave-env", args.stripe_chave_env.is_some()),
    ];
    if let Some((opcao, _)) = opcoes.iter().find(|(_, dada)| *dada) {
        return Err(Erro::Uso(format!(
            "{opcao} nao vale com --emissores: isso e' de cada emissor, no {ARQUIVO} e nas variaveis RUSTNF_EMISSOR_<APELIDO>_* dele"
        )));
    }
    if let Some(nome) = VARIAVEIS
        .into_iter()
        .chain([VARIAVEL_CONFIG])
        .find(|n| !DO_SERVIDOR.contains(n) && definida(n))
    {
        return Err(Erro::Uso(format!(
            "a variavel de ambiente {nome} nao vale com --emissores, porque passaria por cima do {ARQUIVO} de todos: tire-a e configure cada emissor"
        )));
    }
    Ok(())
}

/// As subpastas com um [`ARQUIVO`], por apelido. A que nao o tem nao e' emissor, e o stderr diz.
fn subpastas(pasta: &Path) -> Result<BTreeMap<String, Result<PathBuf, Erro>>, Erro> {
    let ilegivel = |_| Erro::Entrada("nao foi possivel ler a pasta dos emissores".into());
    let mut achadas = BTreeMap::new();
    for item in std::fs::read_dir(pasta).map_err(ilegivel)? {
        let item = item.map_err(ilegivel)?;
        let (caminho, nome) = (item.path(), item.file_name().to_string_lossy().into_owned());
        match std::fs::metadata(&caminho) {
            Ok(m) if m.is_dir() => {}
            Ok(_) => continue,
            // atalho quebrado ou sem permissao: pode ser um emissor, e ele nao some calado
            Err(_) => {
                let e = Erro::Entrada(
                    "nao foi possivel abrir a subpasta (sem permissao, ou atalho quebrado)".into(),
                );
                achadas.insert(nome, Err(e));
                continue;
            }
        }
        match caminho.join(ARQUIVO).try_exists() {
            Ok(false) => eprintln!(
                "aviso: a subpasta {} nao tem {ARQUIVO} e ficou de fora",
                nome.escape_debug()
            ),
            // o que existe e nao se le vira o erro do emissor, e nao sumico
            Ok(true) | Err(_) => {
                achadas.insert(nome, Ok(caminho));
            }
        }
    }
    Ok(achadas)
}

/// O inicio da cobranca do IBS/CBS vale para o processo inteiro: os emissores tem de concordar.
fn aplicar_o_calendario(lidos: &BTreeMap<String, Lido>) -> Result<(), Erro> {
    let mut inicios = BTreeSet::new();
    for l in lidos.values() {
        inicios.insert(
            l.efetiva
                .config
                .inicio_cobranca()?
                .unwrap_or(INICIO_COBRANCA_PADRAO),
        );
    }
    if inicios.len() > 1 {
        return Err(Erro::Uso(
            "os emissores tem [reforma].inicio_cobranca diferentes, e a data e' uma so' no pais: iguale os arquivos ou defina RUSTNF_INICIO_COBRANCA, que vale para todos"
                .into(),
        ));
    }
    if let Some(l) = lidos.values().next() {
        l.efetiva.config.aplicar_calendario()?;
    }
    Ok(())
}

/// Le a pasta e monta os emissores. Cada um que nao sobe fica na lista com o motivo.
///
/// # Errors
///
/// [`Erro::Uso`] para opcao ou variavel que so' vale para um emissor, token de administracao que nao serve, inicio da
/// cobranca diferente entre eles ou nenhum emissor pronto; [`Erro::Entrada`] se a pasta nao se le.
pub(super) fn montar(
    args: &ArgServe,
    pasta: &Path,
    config: Option<&Path>,
    cofre: &dyn Cofre,
) -> Result<Emissores, Erro> {
    recusar_o_que_e_de_um_so(args, config)?;
    let administracao = args.token_admin_env.as_deref().map(token).transpose()?;
    let origens = ajustes(args, &do_servidor()?).origens_permitidas;

    let mut fora: BTreeMap<String, Erro> = BTreeMap::new();
    let mut lidos: BTreeMap<String, Lido> = BTreeMap::new();
    for (apelido, base) in subpastas(pasta)? {
        match base.and_then(|base| ler(&apelido, &base)) {
            Ok(l) => drop(lidos.insert(apelido, l)),
            Err(e) => drop(fora.insert(apelido, e)),
        }
    }
    separar(&mut lidos, &mut fora);
    aplicar_o_calendario(&lidos)?;

    let no_ambiente = tokens_do_ambiente();
    let mut chaves: BTreeMap<String, Tokens> = BTreeMap::new();
    for apelido in lidos.keys() {
        let conferidos = tokens(apelido).and_then(|t| {
            if administracao.as_ref().is_some_and(|a| t.tem(a)) {
                return Err(Erro::Uso(
                    "um token deste emissor e' igual ao de administracao".into(),
                ));
            }
            let este = na_variavel(apelido);
            match no_ambiente.iter().find(|(a, outro)| *a != este && t.tem(outro)) {
                Some((outro, _)) => Err(Erro::Uso(format!(
                    "tem o mesmo token de outro emissor ({PREFIXO}{outro}_*): quem tem o de um abriria o outro"
                ))),
                None => Ok(t),
            }
        });
        match conferidos {
            Ok(t) => drop(chaves.insert(apelido.clone(), t)),
            Err(e) => drop(fora.insert(apelido.clone(), e)),
        }
    }

    let mut emissores = Emissores::novo(administracao, origens);
    for (apelido, t) in chaves {
        let Some(lido) = lidos.get(&apelido) else {
            continue;
        };
        eprintln!("rustnf: emissor {apelido}:");
        configuracao::usar_a_ncm_da_pasta(&lido.efetiva);
        match estado(args, &apelido, lido, t, cofre) {
            Ok(e) => emissores.pronto(&apelido, e),
            Err(e) => drop(fora.insert(apelido, e)),
        }
    }
    for (apelido, erro) in fora {
        let apelido = apelido.escape_debug().to_string();
        eprintln!("rustnf: AVISO: o emissor {apelido} ficou FORA DO AR: {erro}");
        emissores.fora_do_ar(&apelido, erro.to_string());
    }
    if emissores.quantos_prontos() == 0 {
        return Err(Erro::Uso(format!(
            "nenhum emissor pronto: cada um e' uma subpasta com um {ARQUIVO}"
        )));
    }
    Ok(emissores)
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn o_apelido_vai_no_endereco_e_na_variavel_sem_ambiguidade() {
        for bom in ["joao", "joao-silva", "mei-2", "7"] {
            assert!(conferir_apelido(bom).is_ok(), "{bom}");
        }
        let longo = "a".repeat(APELIDO_MAXIMO + 1);
        for ruim in [
            "",
            "Joao",
            "joao_silva",
            "jo\u{e3}o",
            "a b",
            "..",
            "-a",
            "a-",
            &longo,
        ] {
            assert!(conferir_apelido(ruim).is_err(), "{ruim}");
        }
        assert_eq!(
            variavel("joao-silva", "SENHA"),
            "RUSTNF_EMISSOR_JOAO_SILVA_SENHA"
        );
    }

    #[test]
    fn toda_variavel_do_servidor_existe_na_configuracao() {
        for v in DO_SERVIDOR {
            assert!(VARIAVEIS.contains(&v), "{v}");
        }
    }
}
