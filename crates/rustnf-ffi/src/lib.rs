// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Ponte do rustnf para o app Android.
//!
//! O app Kotlin chama estas funcoes pelas ligacoes que o UniFFI gera. O motor roda no proprio
//! aparelho: nao ha servidor nem pareamento. Tudo fica na pasta privada do app ([`Motor::novo`]):
//! a configuracao (`rustnf.toml`), o certificado (`certificado.pfx`) e as notas (`notas/`).
//!
//! A senha do certificado nao fica aqui: o app a guarda cifrada pelo Android Keystore e a entrega
//! a cada chamada que precisa dela.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use rustnf::assinatura::cert_a1::{self, Certificado};
use rustnf::nfse::sefin::{Resultado, Status};
use rustnf_app::cadastros::{Cadastros, Cliente, Modo, Servico};
use rustnf_app::config::{Config, Emitente};
use rustnf_app::notas::Notas;
use rustnf_app::pedido::Emitida;
use rustnf_app::segredo::Segredo;
use serde_json::Value;

uniffi::setup_scaffolding!();

const ARQUIVO_CONFIG: &str = "rustnf.toml";
const ARQUIVO_PFX: &str = "certificado.pfx";
const PASTA_NOTAS: &str = "notas";

/// Versao do rustnf compilada no app.
#[uniffi::export]
pub fn versao() -> String {
    env!("CARGO_PKG_VERSION").to_owned()
}

/// Versao do OpenSSL ligado ao app (o mesmo que faz o mTLS com a Sefin).
#[uniffi::export]
pub fn openssl_versao() -> String {
    openssl::version::version().to_owned()
}

/// CNPJ (numerico ou alfanumerico) com digitos verificadores corretos.
#[uniffi::export]
pub fn cnpj_valido(cnpj: String) -> bool {
    rustnf::chave_dfe::cnpj_valido(&cnpj)
}

/// CPF com digitos verificadores corretos.
#[uniffi::export]
pub fn cpf_valido(cpf: String) -> bool {
    rustnf::chave_dfe::cpf_valido(&cpf)
}

/// Falha que a tela mostra como esta: a mensagem ja vem em portugues e nunca leva senha nem caminho.
#[derive(Debug, uniffi::Error)]
pub enum ErroMotor {
    Falha { mensagem: String },
}

impl std::fmt::Display for ErroMotor {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Falha { mensagem } => f.write_str(mensagem),
        }
    }
}

impl std::error::Error for ErroMotor {}

fn falha(e: impl std::fmt::Display) -> ErroMotor {
    ErroMotor::Falha {
        mensagem: e.to_string(),
    }
}

/// Os dados da empresa (o `[emitente]`) e o ambiente.
#[derive(Debug, Clone, uniffi::Record)]
pub struct Empresa {
    /// CNPJ, sem mascara.
    pub cnpj: String,
    /// Razao social ou nome.
    pub nome: String,
    /// Inscricao municipal; vazio = nao informar.
    pub inscricao_municipal: String,
    /// Codigo IBGE do municipio, 7 digitos.
    pub municipio: String,
    /// 1 nao optante, 2 MEI, 3 ME/EPP.
    pub op_simples: u8,
    /// `true` = producao (nota com valor fiscal); `false` = producao restrita (teste).
    pub producao: bool,
    /// Serie da DPS (ate 5 digitos); vazio = 1.
    pub serie: String,
    /// O numero da proxima nota nesta serie e neste ambiente. So' anda para a frente.
    pub proximo_numero: u64,
}

fn serie_ou_padrao(serie: &str) -> String {
    let s = serie.trim();
    if s.is_empty() { "1" } else { s }.to_owned()
}

/// O certificado aberto, para a tela. Nunca leva a chave nem a senha.
#[derive(Debug, Clone, uniffi::Record)]
pub struct ResumoCertificado {
    /// Assina hoje.
    pub ok: bool,
    /// Frase pronta para a tela.
    pub frase: String,
    pub avisos: Vec<String>,
    pub titular: String,
    /// CNPJ inteiro ou CPF mascarado.
    pub documento: String,
    /// `AAAA-MM-DD`.
    pub valido_ate: String,
    pub dias_restantes: i64,
}

impl ResumoCertificado {
    fn de(c: &Certificado, cnpj_empresa: Option<&str>) -> Self {
        let r = c.resumo_de_agora(cnpj_empresa);
        Self {
            ok: r.ok,
            frase: r.frase,
            avisos: r.avisos,
            titular: r.titular,
            documento: r.documento,
            valido_ate: r.valido_ate,
            dias_restantes: r.dias_restantes,
        }
    }
}

/// O que o formulario de emissao manda: o servico prestado a um tomador.
#[derive(Debug, Clone, uniffi::Record)]
pub struct PedidoServico {
    /// CPF ou CNPJ do tomador, sem mascara; vazio = tomador nao identificado.
    pub tomador_documento: String,
    pub tomador_nome: String,
    /// Codigo de tributacao nacional, 6 digitos.
    pub codigo_servico: String,
    pub descricao: String,
    /// Valor do servico (`150`, `150,50`).
    pub valor: String,
}

/// A nota emitida, para a tela. Rejeicao e falha de rede chegam como [`ErroMotor`], com o motivo.
#[derive(Debug, Clone, uniffi::Record)]
pub struct Emissao {
    /// O status da Sefin (`autorizada`).
    pub situacao: String,
    /// Chave de acesso da nota (vazia se nao autorizada).
    pub chave: String,
    /// Numero da NFS-e (vazio se nao autorizada).
    pub numero: String,
    /// Frase pronta: o que aconteceu e o que fazer.
    pub resumo: String,
    /// A resposta inteira em JSON, para quem quiser o detalhe.
    pub json: String,
}

/// Um cliente salvo, para a lista da tela de emissao.
#[derive(Debug, Clone, uniffi::Record)]
pub struct ClienteSalvo {
    /// A chave do cadastro (o nome, ou o nome com o final do documento quando ha dois iguais).
    pub apelido: String,
    /// CPF ou CNPJ, sem mascara.
    pub documento: String,
    pub nome: String,
}

/// Um servico salvo, para a lista da tela de emissao.
#[derive(Debug, Clone, uniffi::Record)]
pub struct ServicoSalvo {
    /// A chave do cadastro (a descricao encurtada).
    pub codigo: String,
    pub descricao: String,
    /// Codigo de tributacao nacional, 6 digitos.
    pub codigo_servico: String,
    /// Valor de costume, com virgula (`150,50`); vazio = sem valor salvo.
    pub valor: String,
}

/// O motor do app: tudo dentro de uma pasta privada.
#[derive(uniffi::Object)]
pub struct Motor {
    pasta: PathBuf,
}

impl Motor {
    fn caminho_config(&self) -> PathBuf {
        self.pasta.join(ARQUIVO_CONFIG)
    }

    fn caminho_pfx(&self) -> PathBuf {
        self.pasta.join(ARQUIVO_PFX)
    }

    fn config(&self) -> Result<Config, ErroMotor> {
        let caminho = self.caminho_config();
        if !caminho.exists() {
            return Ok(Config::default());
        }
        Config::ler(&caminho).map_err(falha)
    }

    fn abrir_certificado(&self, senha: String) -> Result<Certificado, ErroMotor> {
        if !self.caminho_pfx().exists() {
            return Err(falha("nenhum certificado importado"));
        }
        rustnf_app::certificado::abrir(&self.caminho_pfx(), &Segredo::novo(senha)).map_err(falha)
    }

    fn runtime() -> Result<tokio::runtime::Runtime, ErroMotor> {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|_| falha("nao foi possivel preparar a conexao"))
    }

    /// Uma pasta de notas por ambiente: os numeros gastos em teste nao empurram a numeracao de producao.
    fn pasta_notas(&self, config: &Config) -> PathBuf {
        let ambiente = if Self::ambiente(config) == 1 {
            "producao"
        } else {
            "restrita"
        };
        self.pasta.join(PASTA_NOTAS).join(ambiente)
    }

    fn notas(&self, config: &Config) -> Result<Notas, ErroMotor> {
        Notas::abrir(self.pasta_notas(config)).map_err(falha)
    }

    /// Os cadastros ficam na raiz do app, fora da pasta de notas de cada ambiente: o cliente salvo no teste segue
    /// valendo na producao.
    fn cadastros(&self) -> Result<Cadastros, ErroMotor> {
        std::fs::create_dir_all(&self.pasta)
            .map_err(|_| falha("nao foi possivel criar a pasta do app"))?;
        Cadastros::abrir(&self.pasta).map_err(falha)
    }

    fn ambiente(config: &Config) -> u8 {
        if config.sefin.ambiente == "producao" {
            1
        } else {
            2
        }
    }
}

fn documento_da_empresa(config: &Config) -> Option<&str> {
    let e = &config.emitente;
    let d = if e.cnpj.is_empty() { &e.cpf } else { &e.cnpj };
    (!d.is_empty()).then_some(d.as_str())
}

fn escrever_atomico(destino: &Path, bytes: &[u8]) -> Result<(), ErroMotor> {
    let temporario = destino.with_extension("novo");
    std::fs::write(&temporario, bytes)
        .map_err(|_| falha("nao foi possivel gravar o certificado"))?;
    std::fs::rename(&temporario, destino)
        .map_err(|_| falha("nao foi possivel gravar o certificado"))
}

#[uniffi::export]
impl Motor {
    /// O motor sobre a pasta privada do app (no Android, `Context.filesDir`).
    #[uniffi::constructor]
    pub fn novo(pasta: String) -> Arc<Self> {
        Arc::new(Self {
            pasta: PathBuf::from(pasta),
        })
    }

    /// A empresa configurada; sem configuracao, tudo vazio, MEI e producao restrita.
    pub fn empresa(&self) -> Result<Empresa, ErroMotor> {
        let c = self.config()?;
        let novo = !self.caminho_config().exists();
        Ok(Empresa {
            cnpj: c.emitente.cnpj.clone(),
            nome: c.emitente.nome.clone(),
            inscricao_municipal: c.emitente.inscricao_municipal.clone(),
            municipio: c.emitente.municipio.clone(),
            op_simples: if novo { 2 } else { c.emitente.op_simples },
            producao: Self::ambiente(&c) == 1,
            serie: serie_ou_padrao(&c.emitente.serie),
            proximo_numero: self
                .notas(&c)?
                .proximo_numero(&serie_ou_padrao(&c.emitente.serie))
                .map_err(falha)?,
        })
    }

    /// Grava a empresa, conferindo os campos antes.
    pub fn salvar_empresa(&self, empresa: Empresa) -> Result<(), ErroMotor> {
        let mut c = self.config()?;
        c.emitente = Emitente {
            cnpj: empresa.cnpj.trim().to_uppercase(),
            nome: empresa.nome.trim().to_owned(),
            inscricao_municipal: empresa.inscricao_municipal.trim().to_owned(),
            municipio: empresa.municipio.trim().to_owned(),
            op_simples: empresa.op_simples,
            serie: serie_ou_padrao(&empresa.serie),
            ..c.emitente
        };
        c.sefin.ambiente = if empresa.producao {
            "producao"
        } else {
            "restrita"
        }
        .into();
        c.sefin.pfx = self.caminho_pfx().to_string_lossy().into_owned();
        c.notas.pasta = self.pasta_notas(&c).to_string_lossy().into_owned();
        c.validar().map_err(falha)?;
        std::fs::create_dir_all(&self.pasta)
            .map_err(|_| falha("nao foi possivel criar a pasta do app"))?;
        // a numeracao: so' anda para a frente (quem ja emitia por outro sistema continua de la)
        let notas = self.notas(&c)?;
        let serie = c.emitente.serie.clone();
        let atual = notas.proximo_numero(&serie).map_err(falha)?;
        if empresa.proximo_numero < atual {
            return Err(falha(format!(
                "o proximo numero nao pode voltar: neste aparelho a serie {serie} ja esta no {atual}"
            )));
        }
        if empresa.proximo_numero > atual {
            notas
                .definir_proximo(&serie, empresa.proximo_numero)
                .map_err(falha)?;
        }
        c.salvar(&self.caminho_config()).map_err(falha)
    }

    /// Ha certificado importado?
    pub fn tem_certificado(&self) -> bool {
        self.caminho_pfx().exists()
    }

    /// Importa o `.pfx`: so' grava se a senha o abrir.
    pub fn importar_certificado(
        &self,
        pfx: Vec<u8>,
        senha: String,
    ) -> Result<ResumoCertificado, ErroMotor> {
        let pfx = zeroize::Zeroizing::new(pfx);
        if pfx.len() as u64 > rustnf_app::certificado::LIMITE_PFX {
            return Err(falha("o certificado passa de 16 MiB"));
        }
        let senha = zeroize::Zeroizing::new(senha);
        let certificado = cert_a1::carregar(&pfx, &senha).map_err(falha)?;
        let config = self.config()?;
        let resumo = ResumoCertificado::de(&certificado, documento_da_empresa(&config));
        std::fs::create_dir_all(&self.pasta)
            .map_err(|_| falha("nao foi possivel criar a pasta do app"))?;
        escrever_atomico(&self.caminho_pfx(), &pfx)?;
        Ok(resumo)
    }

    /// Abre o certificado importado com a senha.
    pub fn certificado(&self, senha: String) -> Result<ResumoCertificado, ErroMotor> {
        let c = self.abrir_certificado(senha)?;
        let config = self.config()?;
        Ok(ResumoCertificado::de(&c, documento_da_empresa(&config)))
    }

    /// Apaga o certificado importado.
    pub fn remover_certificado(&self) -> Result<(), ErroMotor> {
        match std::fs::remove_file(self.caminho_pfx()) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(_) => Err(falha("nao foi possivel apagar o certificado")),
        }
    }

    /// Uma chamada real a Sefin Nacional com o certificado e o ambiente configurados. Devolve a frase do resultado.
    pub fn testar_conexao(&self, senha: String) -> Result<String, ErroMotor> {
        let config = self.config()?;
        let certificado = self.abrir_certificado(senha)?;
        let resumo = certificado.resumo_de_agora(documento_da_empresa(&config));
        if !resumo.ok {
            return Err(falha(resumo.frase));
        }
        let cliente = rustnf_app::certificado::cliente(
            certificado,
            Self::ambiente(&config),
            config.sefin.algoritmo(),
            Duration::from_secs(config.sefin.tempo_limite_s),
            &config.sefin.leiaute,
        )
        .map_err(falha)?;
        let (ok, frase) = Self::runtime()?.block_on(cliente.testar());
        if ok {
            Ok(frase)
        } else {
            Err(falha(frase))
        }
    }

    /// Emite a NFS-e do servico, com a numeracao da pasta de notas.
    pub fn emitir(&self, senha: String, pedido: PedidoServico) -> Result<Emissao, ErroMotor> {
        let config = self.config()?;
        if config.emitente.cnpj.is_empty() && config.emitente.cpf.is_empty() {
            return Err(falha("preencha os dados da empresa antes de emitir"));
        }
        let emissor = rustnf_app::certificado::emissor(
            &self.caminho_pfx(),
            &Segredo::novo(senha),
            Self::ambiente(&config),
            config.sefin.algoritmo(),
            Duration::from_secs(config.sefin.tempo_limite_s),
            &config.sefin.leiaute,
            Some(&self.pasta_notas(&config)),
        )
        .map_err(falha)?;
        let notas = self.notas(&config)?;
        let json = montar_pedido(&pedido);
        let emitida = Self::runtime()?
            .block_on(rustnf_app::pedido::emitir_pedido_completo(
                emissor.as_ref(),
                json,
                &config.emitente,
                config.sefin.folga_relogio_s,
                Some(&notas),
            ))
            .map_err(falha)?;
        emissao_de(&emitida)
    }

    /// Os clientes salvos, em ordem de nome. `busca` filtra pelo nome (sem acento nem maiusculas) ou pelo documento.
    pub fn clientes(&self, busca: String) -> Result<Vec<ClienteSalvo>, ErroMotor> {
        let lista = self.cadastros()?.clientes().listar(&busca).map_err(falha)?;
        Ok(lista.into_iter().map(cliente_salvo).collect())
    }

    /// Salva o tomador para as proximas notas. O mesmo documento troca o cadastro que ja existe (o nome novo vale);
    /// documento novo cria um, com o nome como apelido.
    pub fn salvar_cliente(
        &self,
        documento: String,
        nome: String,
    ) -> Result<ClienteSalvo, ErroMotor> {
        let clientes = self.cadastros()?.clientes();
        let documento: String = documento
            .chars()
            .filter(char::is_ascii_alphanumeric)
            .collect::<String>()
            .to_uppercase();
        let nome = nome.trim().to_owned();
        let existente = clientes
            .listar(&documento)
            .map_err(falha)?
            .into_iter()
            .find(|c| !documento.is_empty() && c.documento == documento);
        let (apelido, modo) = match existente {
            Some(c) => (c.apelido, Modo::Trocar),
            None => (
                apelido_livre(&nome, &documento, &clientes_chaves(&clientes)?),
                Modo::Criar,
            ),
        };
        let gravado = clientes
            .gravar(
                Cliente {
                    apelido,
                    documento,
                    nome,
                    ..Cliente::default()
                },
                modo,
            )
            .map_err(falha)?;
        Ok(cliente_salvo(gravado))
    }

    /// Apaga o cliente salvo de apelido exato.
    pub fn apagar_cliente(&self, apelido: String) -> Result<(), ErroMotor> {
        self.cadastros()?
            .clientes()
            .apagar(&apelido)
            .map(|_| ())
            .map_err(falha)
    }

    /// Os servicos salvos, em ordem de descricao. `busca` filtra pela descricao (sem acento nem maiusculas).
    pub fn servicos(&self, busca: String) -> Result<Vec<ServicoSalvo>, ErroMotor> {
        let lista = self.cadastros()?.servicos().listar(&busca).map_err(falha)?;
        Ok(lista.into_iter().map(servico_salvo).collect())
    }

    /// Salva o servico para as proximas notas. A mesma descricao com o mesmo codigo troca o que ja existe (o valor
    /// novo vale); senao cria um, com a descricao encurtada como chave.
    pub fn salvar_servico(
        &self,
        codigo_servico: String,
        descricao: String,
        valor: String,
    ) -> Result<ServicoSalvo, ErroMotor> {
        let servicos = self.cadastros()?.servicos();
        let ctribnac: String = codigo_servico
            .chars()
            .filter(char::is_ascii_digit)
            .collect();
        let descricao = descricao.trim().to_owned();
        let existente = servicos.listar("").map_err(falha)?.into_iter().find(|s| {
            s.ctribnac == ctribnac && s.descricao.to_lowercase() == descricao.to_lowercase()
        });
        let (codigo, modo) = match existente {
            Some(s) => (s.codigo, Modo::Trocar),
            None => {
                let chaves: Vec<String> = servicos
                    .listar("")
                    .map_err(falha)?
                    .into_iter()
                    .map(|s| s.codigo)
                    .collect();
                (apelido_livre(&descricao, &ctribnac, &chaves), Modo::Criar)
            }
        };
        let gravado = servicos
            .gravar(
                Servico {
                    codigo,
                    descricao,
                    ctribnac,
                    valor: valor.trim().replace(',', "."),
                    ..Servico::default()
                },
                modo,
            )
            .map_err(falha)?;
        Ok(servico_salvo(gravado))
    }

    /// Apaga o servico salvo de chave exata.
    pub fn apagar_servico(&self, codigo: String) -> Result<(), ErroMotor> {
        self.cadastros()?
            .servicos()
            .apagar(&codigo)
            .map(|_| ())
            .map_err(falha)
    }
}

fn cliente_salvo(c: Cliente) -> ClienteSalvo {
    ClienteSalvo {
        apelido: c.apelido,
        documento: c.documento,
        nome: c.nome,
    }
}

fn servico_salvo(s: Servico) -> ServicoSalvo {
    ServicoSalvo {
        codigo: s.codigo,
        descricao: s.descricao,
        codigo_servico: s.ctribnac,
        valor: s.valor.replace('.', ","),
    }
}

fn clientes_chaves(
    clientes: &rustnf_app::cadastros::Conjunto<Cliente>,
) -> Result<Vec<String>, ErroMotor> {
    Ok(clientes
        .listar("")
        .map_err(falha)?
        .into_iter()
        .map(|c| c.apelido)
        .collect())
}

/// Teto da chave de um cadastro (o `apelido` da lib aceita ate 60 caracteres).
const TETO_CHAVE: usize = 60;

/// Uma chave de cadastro a partir de um texto (o nome do cliente, a descricao do servico): sem barra nem quebra de
/// linha, encurtada, e com o final de `distintivo` quando ja ha outra igual (sem diferenca de maiusculas).
fn apelido_livre(texto: &str, distintivo: &str, existentes: &[String]) -> String {
    let limpo: String = texto
        .chars()
        .map(|c| {
            if c.is_control() || matches!(c, '/' | '\\') {
                ' '
            } else {
                c
            }
        })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let encurtar = |t: &str, teto: usize| {
        t.chars()
            .take(teto)
            .collect::<String>()
            .trim_end()
            .to_owned()
    };
    let ocupado = |t: &str| {
        existentes
            .iter()
            .any(|e| e.to_lowercase() == t.to_lowercase())
    };
    let base = encurtar(&limpo, TETO_CHAVE);
    if !ocupado(&base) {
        return base;
    }
    let fim: String = distintivo
        .chars()
        .rev()
        .take(4)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    for n in 1u32.. {
        let sufixo = if n == 1 {
            format!(" ({fim})")
        } else {
            format!(" ({fim}-{n})")
        };
        let candidato = format!(
            "{}{sufixo}",
            encurtar(&limpo, TETO_CHAVE - sufixo.chars().count())
        );
        if !ocupado(&candidato) {
            return candidato;
        }
    }
    unreachable!("ha sempre um sufixo livre")
}

fn montar_pedido(p: &PedidoServico) -> Value {
    let hoje = chrono::Local::now().format("%Y-%m-%d").to_string();
    let mut pedido = serde_json::json!({
        "competencia": hoje,
        "servico": {
            "ctribnac": p.codigo_servico.trim(),
            "descricao": p.descricao.trim(),
        },
        "valores": {
            "servico": p.valor.trim().replace(',', "."),
            "municipal": { "tributacao": 1, "retencao": 1 },
        },
    });
    let documento: String = p
        .tomador_documento
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .collect();
    if !documento.is_empty() {
        pedido["tomador"] = serde_json::json!({
            "documento": documento.to_uppercase(),
            "nome": p.tomador_nome.trim(),
        });
    }
    pedido
}

/// Teto do detalhe tecnico (a resposta crua da Sefin) anexado a uma falha.
const TETO_DETALHE: usize = 1500;

/// O que a Sefin respondeu, cru, para quem precisa pedir ajuda: so' quando a resposta nao virou uma
/// mensagem que a tela ja mostra.
fn detalhe_tecnico(r: &Resultado) -> Option<String> {
    let mut d = match &r.corpo {
        Some(c) => c.to_string(),
        None if !r.detalhe.is_empty() => r.detalhe.clone(),
        None => return None,
    };
    if d.len() > TETO_DETALHE {
        let mut corte = TETO_DETALHE;
        while !d.is_char_boundary(corte) {
            corte -= 1;
        }
        d.truncate(corte);
        d.push_str("...");
    }
    Some(d)
}

fn emissao_de(e: &Emitida) -> Result<Emissao, ErroMotor> {
    let r = &e.resultado;
    if r.status != Status::Autorizada {
        let mut texto = r.frase.clone();
        if r.erros.is_empty() {
            if let Some(d) = detalhe_tecnico(r) {
                texto = format!("{texto}\n\nDetalhe tecnico (HTTP {}): {d}", r.http);
            }
        }
        return Err(falha(texto));
    }
    let mut resumo = r.frase.clone();
    if let Some(aviso) = e.aviso {
        resumo = format!("{resumo}\n{aviso}");
    }
    if !e.diferencas.is_empty() {
        resumo = format!(
            "{resumo}\nATENCAO: a nota que ja existia difere do pedido em: {}",
            e.diferencas.join(", ")
        );
    }
    let json = rustnf_app::emissao::resultado_json(r)
        .map(|v| serde_json::to_string_pretty(&v).unwrap_or_default())
        .unwrap_or_default();
    Ok(Emissao {
        situacao: "autorizada".into(),
        chave: r.chave.clone(),
        numero: r
            .nfse
            .as_ref()
            .map(|n| n.numero.clone())
            .unwrap_or_default(),
        resumo,
        json,
    })
}

#[cfg(test)]
mod testes {
    use super::*;

    struct Pasta(PathBuf);

    impl Pasta {
        fn nova(nome: &str) -> Self {
            let p = std::env::temp_dir().join(format!("rustnf-ffi-{nome}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&p);
            std::fs::create_dir_all(&p).unwrap();
            Self(p)
        }
        fn texto(&self) -> String {
            self.0.to_string_lossy().into_owned()
        }
    }

    impl Drop for Pasta {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn cnpj_e_versao() {
        assert!(cnpj_valido("11222333000181".into()));
        assert!(!cnpj_valido("11222333000180".into()));
        assert!(cpf_valido("52998224725".into()));
        assert_eq!(versao(), env!("CARGO_PKG_VERSION"));
        assert!(openssl_versao().starts_with("OpenSSL"));
    }

    #[test]
    fn empresa_nova_e_mei_restrita_e_salva_e_volta() {
        let pasta = Pasta::nova("empresa");
        let motor = Motor::novo(pasta.texto());
        let e = motor.empresa().unwrap();
        assert_eq!(e.op_simples, 2);
        assert!(!e.producao);
        assert_eq!(e.serie, "1");
        assert_eq!(e.proximo_numero, 1);
        let e = Empresa {
            cnpj: "11222333000181".into(),
            nome: "EMPRESA TESTE".into(),
            inscricao_municipal: String::new(),
            municipio: "3550308".into(),
            op_simples: 2,
            producao: false,
            serie: String::new(),
            proximo_numero: 1,
        };
        motor.salvar_empresa(e.clone()).unwrap();
        let lida = motor.empresa().unwrap();
        assert_eq!(lida.cnpj, "11222333000181");
        assert_eq!(lida.municipio, "3550308");
        assert_eq!(lida.op_simples, 2);
        assert_eq!(lida.serie, "1");

        // quem ja emitia por outro sistema continua de la; voltar e' recusado
        motor
            .salvar_empresa(Empresa {
                proximo_numero: 42,
                ..e.clone()
            })
            .unwrap();
        assert_eq!(motor.empresa().unwrap().proximo_numero, 42);
        let erro = motor
            .salvar_empresa(Empresa {
                proximo_numero: 5,
                ..e.clone()
            })
            .unwrap_err();
        assert!(erro.to_string().contains("nao pode voltar"));

        // a producao tem numeracao propria
        let p = motor
            .salvar_empresa(Empresa {
                producao: true,
                proximo_numero: 1,
                ..e
            })
            .and_then(|()| motor.empresa())
            .unwrap();
        assert!(p.producao);
        assert_eq!(p.proximo_numero, 1);
    }

    #[test]
    fn importar_so_grava_com_a_senha_certa_e_nao_vaza() {
        let pasta = Pasta::nova("cert");
        let motor = Motor::novo(pasta.texto());
        let pfx = cert_a1::gerar_teste(
            "11222333000181",
            "EMPRESA TESTE",
            "certa",
            365,
            false,
            false,
            chrono::Utc::now(),
        )
        .unwrap();
        let erro = motor
            .importar_certificado(pfx.clone(), "errada".into())
            .unwrap_err();
        assert!(!erro.to_string().contains("errada"));
        assert!(!motor.tem_certificado());
        let r = motor.importar_certificado(pfx, "certa".into()).unwrap();
        assert_eq!(r.documento, "11222333000181");
        assert!(motor.tem_certificado());
        assert!(motor.certificado("certa".into()).is_ok());
        motor.remover_certificado().unwrap();
        assert!(!motor.tem_certificado());
    }

    #[test]
    fn pedido_tira_mascara_e_omite_tomador_vazio() {
        let p = PedidoServico {
            tomador_documento: "529.982.247-25".into(),
            tomador_nome: " Maria ".into(),
            codigo_servico: "140101".into(),
            descricao: "Revisao".into(),
            valor: "150,50".into(),
        };
        let v = montar_pedido(&p);
        assert_eq!(v["tomador"]["documento"], "52998224725");
        assert_eq!(v["tomador"]["nome"], "Maria");
        assert_eq!(v["valores"]["servico"], "150.50");
        let sem = montar_pedido(&PedidoServico {
            tomador_documento: String::new(),
            ..p
        });
        assert!(sem.get("tomador").is_none());
    }

    #[test]
    fn cliente_salvo_pelo_documento_troca_e_nao_duplica() {
        let pasta = Pasta::nova("clientes");
        let motor = Motor::novo(pasta.texto());
        assert!(motor.clientes(String::new()).unwrap().is_empty());
        let a = motor
            .salvar_cliente("529.982.247-25".into(), " Maria Silva ".into())
            .unwrap();
        assert_eq!(
            (a.apelido.as_str(), a.documento.as_str(), a.nome.as_str()),
            ("Maria Silva", "52998224725", "Maria Silva")
        );
        // o mesmo documento de novo: troca o nome, nao cria outro
        let b = motor
            .salvar_cliente("52998224725".into(), "Maria S. Souza".into())
            .unwrap();
        assert_eq!(b.apelido, "Maria Silva");
        let lista = motor.clientes(String::new()).unwrap();
        assert_eq!(lista.len(), 1);
        assert_eq!(lista[0].nome, "Maria S. Souza");
        // outro documento com o mesmo nome: outra chave, com o final do documento
        let c = motor
            .salvar_cliente("11222333000181".into(), "maria silva".into())
            .unwrap();
        assert_eq!(c.apelido, "maria silva (0181)");
        assert_eq!(motor.clientes("0181".into()).unwrap().len(), 1);
        assert_eq!(motor.clientes("MARIA".into()).unwrap().len(), 2);
        // documento errado volta em palavras, sem gravar
        assert!(motor
            .salvar_cliente("52998224700".into(), "X".into())
            .is_err());
        motor.apagar_cliente("Maria Silva".into()).unwrap();
        assert_eq!(motor.clientes(String::new()).unwrap().len(), 1);
    }

    #[test]
    fn servico_salvo_pela_descricao_troca_o_valor() {
        let pasta = Pasta::nova("servicos");
        let motor = Motor::novo(pasta.texto());
        let s = motor
            .salvar_servico(
                "14.01.01".into(),
                "Revisao do ar-condicionado".into(),
                "150,5".into(),
            )
            .unwrap();
        assert_eq!(s.codigo_servico, "140101");
        assert_eq!(s.valor, "150,5");
        let t = motor
            .salvar_servico(
                "140101".into(),
                "revisao do ar-condicionado".into(),
                "180,00".into(),
            )
            .unwrap();
        assert_eq!(t.codigo, s.codigo);
        let lista = motor.servicos(String::new()).unwrap();
        assert_eq!(lista.len(), 1);
        assert_eq!(lista[0].valor, "180,00");
        // sem valor de costume tambem serve; codigo de servico errado e' recusado
        assert!(motor
            .salvar_servico("140101".into(), "Limpeza".into(), String::new())
            .is_ok());
        assert!(motor
            .salvar_servico("1401".into(), "Outro".into(), String::new())
            .is_err());
        assert_eq!(motor.servicos("CONDICIONADO".into()).unwrap().len(), 1);
        motor.apagar_servico(s.codigo).unwrap();
        assert_eq!(motor.servicos(String::new()).unwrap().len(), 1);
    }

    #[test]
    fn chave_do_cadastro_sem_barra_curta_e_sem_repetir() {
        assert_eq!(apelido_livre("Servico a/b\nc", "1", &[]), "Servico a b c");
        let longo = "x".repeat(80);
        assert_eq!(apelido_livre(&longo, "1", &[]).chars().count(), TETO_CHAVE);
        let existentes = vec!["Ana".to_string(), "ana (9999)".to_string()];
        assert_eq!(
            apelido_livre("ANA", "123459999", &existentes),
            "ANA (9999-2)"
        );
        let cheio = vec!["x".repeat(TETO_CHAVE)];
        let c = apelido_livre(&longo, "1234", &cheio);
        assert!(c.ends_with(" (1234)") && c.chars().count() == TETO_CHAVE);
    }
}
