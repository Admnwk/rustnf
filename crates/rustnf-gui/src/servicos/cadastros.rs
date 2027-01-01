// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Os cadastros de clientes e de servicos, fora da tela: ler, gravar, apagar, exportar e importar. Tudo passa pelo
//! `rustnf_app::cadastros` que a linha de comando, o servidor e o `rustnf mcp` usam: a janela nao tem regra de cadastro
//! propria, e os quatro escrevem no MESMO arquivo, sob a trava da pasta de notas (dois processos gravando ao mesmo tempo
//! se enfileiram: um espera o outro terminar, e o segundo a gravar o mesmo apelido recebe a recusa de "ja existe"). Tudo
//! aqui bloqueia (disco): quem chama roda fora da linha da tela. Nenhum caminho nem o documento inteiro vai para mensagem.

use std::io::Read;
use std::path::Path;

use rustnf_app::cadastros::{Cadastros, Conjunto, Formato, Importacao, Item, Modo, Previsao};
use rustnf_app::config::Config;
use rustnf_app::erro::Erro;

use super::Servicos;
use crate::modelo::cadastro_form::erro_geral;

/// O maior arquivo que uma importacao le (um CSV de milhares de clientes cabe folgado).
const LIMITE_DO_ARQUIVO: u64 = 16 * 1024 * 1024;

/// Por que uma operacao de cadastro nao deu certo, em palavras.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ErroDoCadastro {
    /// A configuracao nao tem pasta de notas: sem ela nao ha onde guardar os cadastros.
    SemPasta,
    /// A recusa da aplicacao, com a mensagem ORIGINAL dela (a tela a poe ao lado do campo, ou em palavras).
    Recusa(String),
    /// O arquivo escolhido nao pode ser lido ou escrito: a frase diz por que.
    Arquivo(String),
}

impl ErroDoCadastro {
    /// A frase para a tela.
    #[must_use]
    pub fn texto(&self) -> String {
        match self {
            Self::SemPasta => {
                "Os cadastros ficam dentro da pasta de notas, e ela ainda não foi configurada. Escolha a pasta em Configurações, em Notas e DANFSe."
                    .into()
            }
            Self::Recusa(m) => erro_geral(m),
            Self::Arquivo(t) => t.clone(),
        }
    }
}

impl From<Erro> for ErroDoCadastro {
    fn from(e: Erro) -> Self {
        Self::Recusa(e.mensagem())
    }
}

/// Os cadastros da configuracao, ou o motivo de nao haver.
fn abrir(config: &Config) -> Result<Cadastros, ErroDoCadastro> {
    let pasta = config.notas.pasta.trim();
    if pasta.is_empty() {
        return Err(ErroDoCadastro::SemPasta);
    }
    Cadastros::abrir(pasta).map_err(ErroDoCadastro::from)
}

fn conjunto<T: Item>(config: &Config) -> Result<Conjunto<T>, ErroDoCadastro> {
    Ok(abrir(config)?.conjunto())
}

/// Le o arquivo escolhido para importar: texto UTF-8, ate o limite.
fn ler_texto(caminho: &Path) -> Result<String, ErroDoCadastro> {
    let nao_abriu = || ErroDoCadastro::Arquivo("Não foi possível ler o arquivo escolhido.".into());
    let arquivo = std::fs::File::open(caminho).map_err(|_| nao_abriu())?;
    let mut bytes = Vec::new();
    arquivo
        .take(LIMITE_DO_ARQUIVO + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| nao_abriu())?;
    if bytes.len() as u64 > LIMITE_DO_ARQUIVO {
        return Err(ErroDoCadastro::Arquivo(
            "O arquivo passa de 16 MB: divida em partes menores.".into(),
        ));
    }
    String::from_utf8(bytes).map_err(|_| {
        ErroDoCadastro::Arquivo(
            "O arquivo precisa estar em UTF-8 (no Excel: Salvar como, CSV UTF-8).".into(),
        )
    })
}

/// O que a janela sabe de um arquivo de importacao antes de gravar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrevisaoDoArquivo {
    /// O texto lido (a importacao grava o mesmo texto que foi conferido).
    pub texto: String,
    /// O formato que o texto tem.
    pub formato: Formato,
    /// O que a importacao faria.
    pub previsao: Previsao,
}

impl Servicos {
    /// Os cadastros de um tipo, em ordem de apelido; `busca` filtra pela mesma regra da aplicacao (sem filtrar de novo).
    ///
    /// # Errors
    ///
    /// [`ErroDoCadastro::SemPasta`], ou a recusa da aplicacao (arquivo ilegivel).
    pub fn listar_cadastro<T: Item>(
        &self,
        config: &Config,
        busca: &str,
    ) -> Result<Vec<T>, ErroDoCadastro> {
        Ok(conjunto::<T>(config)?.listar(busca)?)
    }

    /// Cria (`Criar`) ou troca (`Trocar`) um cadastro. Devolve o que ficou gravado.
    ///
    /// # Errors
    ///
    /// A recusa da aplicacao (campo que nao confere, apelido repetido, cadastro que sumiu) ou a falta da pasta de notas.
    pub fn gravar_cadastro<T: Item>(
        &self,
        config: &Config,
        item: T,
        modo: Modo,
    ) -> Result<T, ErroDoCadastro> {
        Ok(conjunto::<T>(config)?.gravar(item, modo)?)
    }

    /// Troca o cadastro que a pessoa abriu (`antes`) por `item`, se ele ainda e' o mesmo no arquivo: o assistente, a linha de
    /// comando ou outra maquina podem te-lo mudado depois da leitura da tela, e a troca desfaria isso sem ninguem ver.
    ///
    /// # Errors
    ///
    /// Os de [`Self::gravar_cadastro`], e o cadastro que mudou.
    pub fn trocar_cadastro<T: Item>(
        &self,
        config: &Config,
        item: T,
        antes: &T,
    ) -> Result<T, ErroDoCadastro> {
        let mut mudou = false;
        let r = conjunto::<T>(config)?.gravar_pela_lista(|itens| {
            // CALADO-OK: sem a comparacao o cadastro conta como mudado, e a tela manda abrir de novo
            let lido = serde_json::to_value(antes).ok();
            mudou = !itens
                .iter()
                .any(|i| i.chave() == antes.chave() && serde_json::to_value(i).ok() == lido);
            if mudou {
                return Err(rustnf_app::erro::Erro::Entrada("o cadastro mudou".into()));
            }
            Ok((item, Some(antes.chave().to_owned())))
        });
        if mudou {
            return Err(ErroDoCadastro::Arquivo(
                "Este cadastro mudou (ou foi apagado) por outro programa depois que você o abriu, e nada foi gravado. Cancele, abra de novo e refaça a mudança.".into(),
            ));
        }
        Ok(r?)
    }

    /// Apaga o cadastro de apelido (ou codigo) exato.
    ///
    /// # Errors
    ///
    /// A recusa da aplicacao (nao ha esse apelido) ou a falta da pasta de notas.
    pub fn apagar_cadastro<T: Item>(
        &self,
        config: &Config,
        chave: &str,
    ) -> Result<T, ErroDoCadastro> {
        Ok(conjunto::<T>(config)?.apagar(chave)?)
    }

    /// Le o arquivo e diz o que a importacao faria, sem gravar nada.
    ///
    /// # Errors
    ///
    /// O arquivo que nao le, o formato que nao serve ou a falta da pasta de notas.
    pub fn prever_importacao<T: Item>(
        &self,
        config: &Config,
        caminho: &Path,
        substituir: bool,
    ) -> Result<PrevisaoDoArquivo, ErroDoCadastro> {
        let texto = ler_texto(caminho)?;
        let formato = Formato::detectar(&texto);
        let previsao = conjunto::<T>(config)?.prever_importacao(&texto, formato, substituir)?;
        Ok(PrevisaoDoArquivo {
            texto,
            formato,
            previsao,
        })
    }

    /// Importa o texto que a previsao conferiu, tudo ou nada.
    ///
    /// # Errors
    ///
    /// A recusa da aplicacao (o arquivo de cadastros mudou desde a previsao, por exemplo) ou a falta da pasta de notas.
    pub fn importar_cadastro<T: Item>(
        &self,
        config: &Config,
        texto: &str,
        formato: Formato,
        substituir: bool,
    ) -> Result<Importacao, ErroDoCadastro> {
        Ok(conjunto::<T>(config)?.importar(texto, formato, substituir)?)
    }

    /// Exporta todos os cadastros do tipo para o arquivo (CSV ou JSON, o mesmo da linha de comando). Devolve quantos foram.
    ///
    /// # Errors
    ///
    /// A recusa da aplicacao, a falta da pasta de notas ou o arquivo que nao grava.
    pub fn exportar_cadastro<T: Item>(
        &self,
        config: &Config,
        formato: Formato,
        caminho: &Path,
    ) -> Result<usize, ErroDoCadastro> {
        let c = conjunto::<T>(config)?;
        let n = c.listar("")?.len();
        let texto = c.exportar(formato)?;
        std::fs::write(caminho, texto).map_err(|_| {
            ErroDoCadastro::Arquivo("Não foi possível gravar o arquivo escolhido.".into())
        })?;
        Ok(n)
    }
}
