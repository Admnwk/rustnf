// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Os dois segredos da ponte do Stripe no cofre do sistema: o do endpoint do webhook (`whsec_...`) e a chave RESTRITA
//! da API (`rk_...`). Como o CSC da NFC-e, o VALOR nunca vai ao arquivo de configuracao, ao log, a mensagem de erro nem
//! a pasta de notas: a tela e a linha de comando so' dizem se esta guardado. Cada um tem o item proprio, por emitente:
//! `stripe-webhook:<documento>` e `stripe-chave:<documento>`.
//!
//! O valor e' conferido ao guardar e de novo ao ler: a chave secreta inteira (`sk_...`, inclusive a de organizacao,
//! `sk_org_...`) nunca chega ao servidor, porque a ponte so' le e a chave restrita limita o estrago se vazar. Fonte dos
//! prefixos: <https://docs.stripe.com/keys> (`sk_` acesso total, `rk_` restrita, `rk_live_` em producao) e
//! <https://docs.stripe.com/webhooks> (`whsec_`).

use crate::cofre::{Cofre, ErroCofre};
use crate::config::Config;
use crate::erro::Erro;
use crate::segredo::Segredo;

/// O maior valor aceito (as chaves do Stripe tem pouco mais de 100 caracteres).
pub const TAMANHO_MAXIMO: usize = 512;
/// O minimo de caracteres depois do comeco (`whsec_`, `rk_`).
const MINIMO_DEPOIS_DO_COMECO: usize = 8;

/// Qual dos dois segredos.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Qual {
    /// O segredo do endpoint do webhook (`whsec_...`): confere a assinatura de cada aviso.
    Webhook,
    /// A chave restrita da API (`rk_...`): le a sessao do Checkout com os itens.
    Chave,
}

impl Qual {
    /// Os dois, na ordem da tela.
    pub const OS_DOIS: [Self; 2] = [Self::Webhook, Self::Chave];

    /// O nome para a pessoa.
    #[must_use]
    pub fn nome(self) -> &'static str {
        match self {
            Self::Webhook => "o segredo do webhook (whsec_...)",
            Self::Chave => "a chave restrita do Stripe (rk_...)",
        }
    }

    /// Como o valor comeca.
    #[must_use]
    pub fn comeco(self) -> &'static str {
        match self {
            Self::Webhook => "whsec_",
            Self::Chave => "rk_",
        }
    }

    /// A opcao do `rustnf serve` que passa o valor por variavel de ambiente.
    #[must_use]
    pub fn opcao(self) -> &'static str {
        match self {
            Self::Webhook => "--stripe-segredo-env",
            Self::Chave => "--stripe-chave-env",
        }
    }

    fn item(self) -> &'static str {
        match self {
            Self::Webhook => "stripe-webhook",
            Self::Chave => "stripe-chave",
        }
    }
}

/// De que modo da conta do Stripe e' a chave.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModoDaChave {
    /// Modo de teste (ou sandbox): os pagamentos sao de mentira.
    Teste,
    /// Producao: pagamentos reais.
    Producao,
}

/// O modo da conta pela chave restrita: `rk_live_` e' producao (<https://docs.stripe.com/keys>); `rk_test_`, teste
/// (pelo padrao das chaves de teste: a pagina so' escreve o `rk_live_`). Outro comeco: nao se sabe.
#[must_use]
pub fn modo_da_chave(chave: &Segredo) -> Option<ModoDaChave> {
    let v = chave.expor();
    if v.starts_with("rk_live_") {
        Some(ModoDaChave::Producao)
    } else if v.starts_with("rk_test_") {
        Some(ModoDaChave::Teste)
    } else {
        None
    }
}

/// A conta do Stripe (pela chave) e o ambiente da NFS-e que nao combinam: nada quebra, mas nenhuma venda vira nota
/// sozinha. `None` quando combinam ou quando o modo da chave nao se sabe.
#[must_use]
pub fn aviso_do_modo(modo: Option<ModoDaChave>, producao: bool) -> Option<&'static str> {
    match (modo, producao) {
        (Some(ModoDaChave::Teste), true) => Some(
            "a chave do Stripe e' do modo de teste e a NFS-e sai em producao: pagamento de teste nunca vira nota de producao, nenhuma venda vai virar nota",
        ),
        (Some(ModoDaChave::Producao), false) => Some(
            "a chave do Stripe e' de producao e a NFS-e sai em producao restrita: cada venda real vira pendencia, para emitir pela tela",
        ),
        _ => None,
    }
}

/// O item do cofre: `stripe-webhook:<documento>` ou `stripe-chave:<documento>`.
///
/// # Errors
///
/// [`Erro::Uso`] sem o CNPJ ou o CPF do emitente.
pub fn chave_no_cofre(config: &Config, qual: Qual) -> Result<String, Erro> {
    let e = &config.emitente;
    let documento = if e.cnpj.trim().is_empty() {
        e.cpf.trim()
    } else {
        e.cnpj.trim()
    };
    if documento.is_empty() {
        return Err(Erro::Uso(
            "informe o CNPJ ou CPF do emitente em [emitente]: os segredos do Stripe ficam no cofre sob esse documento"
                .into(),
        ));
    }
    Ok(format!("{}:{documento}", qual.item()))
}

fn recusa(qual: Qual, motivo: &str) -> Erro {
    Erro::Entrada(format!("{}: {motivo}", qual.nome()))
}

/// Confere o valor (sem nunca o repetir na mensagem): nao vazio, ate' [`TAMANHO_MAXIMO`], so' caracteres visiveis do
/// ASCII, com o comeco certo; a chave secreta inteira (`sk_...`) e' recusada com o motivo.
///
/// # Errors
///
/// [`Erro::Entrada`] com o motivo.
pub fn conferir(qual: Qual, valor: &Segredo) -> Result<(), Erro> {
    let v = valor.expor();
    if v.trim().is_empty() {
        return Err(recusa(qual, "veio vazio"));
    }
    if v.len() > TAMANHO_MAXIMO {
        return Err(recusa(
            qual,
            "grande demais: copie de novo do painel do Stripe",
        ));
    }
    if !v.bytes().all(|b| b.is_ascii_graphic()) {
        return Err(recusa(
            qual,
            "tem espaco, quebra de linha ou letra fora do padrao do Stripe: copie de novo do painel do Stripe",
        ));
    }
    if qual == Qual::Chave && v.starts_with("sk_") {
        return Err(Erro::Entrada(
            "use uma chave RESTRITA do Stripe (rk_...), so' de leitura das sessoes do Checkout e dos produtos, e nao a chave secreta (sk_...)"
                .into(),
        ));
    }
    if !v.starts_with(qual.comeco()) {
        return Err(recusa(
            qual,
            &format!("o valor deve comecar por {}", qual.comeco()),
        ));
    }
    if v.len() < qual.comeco().len() + MINIMO_DEPOIS_DO_COMECO {
        return Err(recusa(
            qual,
            "curto demais: copie o valor inteiro do painel do Stripe",
        ));
    }
    Ok(())
}

/// O erro do cofre dito para o Stripe: o caminho sem o cofre e' a opcao do `rustnf serve` (nao a senha do certificado).
fn do_cofre(qual: Qual, e: ErroCofre) -> Erro {
    let causa = match e {
        ErroCofre::ChaveInvalida => {
            return Erro::Uso("cofre de senhas: identificacao do Stripe invalida".into())
        }
        ErroCofre::Desligado => "o cofre de senhas esta desligado (RUSTNF_COFRE=desligado)",
        ErroCofre::NaoSuportado => "este sistema nao tem cofre de senhas ligado",
        _ => "o cofre de senhas do sistema nao respondeu",
    };
    Erro::Entrada(format!(
        "{causa}: passe {} pela variavel de ambiente de {} no `rustnf serve`",
        qual.nome(),
        qual.opcao()
    ))
}

/// Confere o valor e o guarda (ou troca) no cofre, sem os espacos das pontas.
///
/// # Errors
///
/// [`Erro::Uso`] sem documento do emitente; [`Erro::Entrada`] se o valor nao serve (a mensagem nao o repete) ou o
/// cofre nao responde.
pub fn guardar(
    cofre: &dyn Cofre,
    config: &Config,
    qual: Qual,
    valor: &Segredo,
) -> Result<(), Erro> {
    let item = chave_no_cofre(config, qual)?;
    let limpo = Segredo::novo(valor.expor().trim().to_string());
    conferir(qual, &limpo)?;
    cofre.guardar(&item, &limpo).map_err(|e| do_cofre(qual, e))
}

/// Ha item no cofre para este emitente? Nunca devolve o valor.
///
/// # Errors
///
/// Como em [`guardar`].
pub fn existe(cofre: &dyn Cofre, config: &Config, qual: Qual) -> Result<bool, Erro> {
    let item = chave_no_cofre(config, qual)?;
    Ok(cofre.ler(&item).map_err(|e| do_cofre(qual, e))?.is_some())
}

/// O valor guardado, conferido de novo; `None` se nao ha.
///
/// # Errors
///
/// Como em [`guardar`]; o valor guardado que nao serve (gravado por fora do programa) e' recusado com o motivo.
pub fn ler(cofre: &dyn Cofre, config: &Config, qual: Qual) -> Result<Option<Segredo>, Erro> {
    let item = chave_no_cofre(config, qual)?;
    let Some(valor) = cofre.ler(&item).map_err(|e| do_cofre(qual, e))? else {
        return Ok(None);
    };
    conferir(qual, &valor)?;
    Ok(Some(valor))
}

/// Apaga o item do cofre (ausente nao e' erro).
///
/// # Errors
///
/// Como em [`guardar`].
pub fn apagar(cofre: &dyn Cofre, config: &Config, qual: Qual) -> Result<(), Erro> {
    let item = chave_no_cofre(config, qual)?;
    cofre.apagar(&item).map_err(|e| do_cofre(qual, e))
}
