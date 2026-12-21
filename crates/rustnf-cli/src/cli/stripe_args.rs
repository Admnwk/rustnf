// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! As definicoes do `clap` de `rustnf stripe`: os segredos da ponte do Stripe no cofre. A execucao esta em `stripe`.

use clap::{Args, Subcommand, ValueEnum};

/// `rustnf stripe ...`. Codigos de saida do `testar`: 0 os dois guardados e a chave aceita pelo Stripe, 2 falta um
/// deles (ou o cofre nao responde), 3 o Stripe recusou a chave, 4 o Stripe nao respondeu.
#[derive(Debug, Subcommand)]
pub enum AcaoStripe {
    /// Guarda no cofre do sistema um dos dois segredos da ponte, para o emitente da configuracao. Le uma linha do stdin
    /// ou a variavel de `--valor-env`; nunca de argumento de linha de comando. A chave secreta inteira (`sk_...`) e'
    /// recusada: use uma chave restrita.
    Guardar(ArgStripeGuardar),
    /// Diz se os dois estao guardados (nunca o valor) e confere a chave no Stripe, lendo uma sessao do Checkout sem
    /// mudar nada.
    Testar(ArgStripeTestar),
    /// Apaga um dos dois do cofre (ausente nao e' erro).
    Apagar(ArgStripeQual),
    /// As vendas pagas que nao viraram nota sozinhas (`<pasta>/stripe/pendencias/`), da mais antiga para a mais nova, em
    /// JSON. Com `--resolver`, tira da lista a venda que voce resolveu por fora (emitiu a nota, ou a venda nao pede
    /// nota), com a linha no registro.
    Pendencias(ArgStripePendencias),
}

/// Qual segredo.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum QualStripe {
    /// O segredo do endpoint do webhook (`whsec_...`), do painel do Stripe.
    Webhook,
    /// A chave restrita da API (`rk_...`), so' de leitura das sessoes do Checkout e dos produtos.
    Chave,
}

/// O segredo de `rustnf stripe apagar`.
#[derive(Debug, Args)]
pub struct ArgStripeQual {
    /// `webhook` (o segredo do endpoint, `whsec_...`) ou `chave` (a chave restrita, `rk_...`).
    #[arg(value_enum)]
    pub qual: QualStripe,
}

/// `rustnf stripe guardar`.
#[derive(Debug, Args)]
pub struct ArgStripeGuardar {
    /// Qual guardar.
    #[command(flatten)]
    pub qual: ArgStripeQual,
    /// Variavel de ambiente com o valor; sem a opcao, uma linha do stdin.
    #[arg(long, value_name = "VARIAVEL")]
    pub valor_env: Option<String>,
}

/// `rustnf stripe pendencias`.
#[derive(Debug, Args)]
pub struct ArgStripePendencias {
    /// A chave da pendencia resolvida (`stripe-<id da sessao>`, como a lista mostra).
    #[arg(long, value_name = "CHAVE")]
    pub resolver: Option<String>,
}

/// `rustnf stripe testar`.
#[derive(Debug, Args)]
pub struct ArgStripeTestar {
    /// So' diz o que esta guardado, sem falar com o Stripe.
    #[arg(long)]
    pub sem_rede: bool,
}
