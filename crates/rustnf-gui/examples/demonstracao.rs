// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A mesma janela do `rustnf-gui`, mas com um emissor de demonstracao: nada e' enviado a Sefin Nacional. Serve para
//! clicar na interface inteira: emitir (autorizada, rejeitada, sem resposta), ver as notas da pasta, consultar pela
//! chave ou pela DPS, cancelar, conferir a situacao das notas na Sefin, ver o historico de eventos de uma nota, pedir a
//! analise fiscal do cancelamento e confirmar ou recusar uma nota recebida; e, para a NF-e (venda de mercadoria), ver as
//! notas da pasta, abrir o DANFE, conferir na SEFAZ, cancelar, corrigir por carta, inutilizar numeros, retomar a nota
//! sem resposta e testar a conexao, tudo com uma SEFAZ de mentira.
//!
//! ```text
//! cargo run -p rustnf-gui --features demonstracao --example demonstracao -- \
//!     --config rustnf.toml [--resultado autorizada|rejeitada|sem-resposta] \
//!     [--cancelamento registrado|rejeitado|sem-resposta] [--evento registrado|rejeitado|sem-resposta] \
//!     [--nfe-evento registrado|rejeitado|sem-resposta] [--nfe-emissao autorizada|rejeitada|sem-resposta|fora|epec-recusada] \
//!     [--nfce-emissao autorizada|rejeitada|sem-resposta|fora] [--nfe-recebidas normal|espera|vazio] [--nfse-recebidas normal|espera|vazio] \
//!     [--aguardando normal|vazio] [--cadastros normal|vazio] [--atraso-ms 1200]
//! ```
//!
//! `--resultado` e' o roteiro da emissao: `autorizada` (padrao) autoriza a nota; `rejeitada` devolve duas mensagens de
//! rejeicao; `sem-resposta` deixa a primeira tentativa sem resposta e recupera a nota na segunda ("Tentar de novo").
//! `--cancelamento` e' o roteiro do cancelamento: `registrado` (padrao); `rejeitado` devolve duas mensagens;
//! `sem-resposta` deixa o primeiro pedido sem resposta e registra no segundo; `rejeitado` reproduz a recusa do
//! cancelamento direto (a mensagem diz que o prazo passou). `--evento` e' o mesmo roteiro para os pedidos de analise
//! fiscal, de confirmacao e de recusa. A demonstracao tambem "recebeu" uma nota de outra pessoa, com o emitente das
//! Configuracoes como tomador: o programa escreve a chave dela ao abrir; cole-a em Consultar para ver Confirmar e
//! Recusar. A consulta devolve as notas que a
//! demonstracao autorizou e as que estao na pasta de notas do ensaio. A nota autorizada entra de verdade na pasta de
//! notas do arquivo de configuracao indicado: use uma pasta de ensaio.
//!
//! `--nfe-emissao` e' o roteiro da SEFAZ de mentira para a EMISSAO da NF-e pela janela (Nova nota, NF-e): `autorizada`
//! (padrao); `rejeitada` recusa a primeira tentativa (NCM inexistente) e autoriza a seguinte com o mesmo numero;
//! `sem-resposta` deixa a primeira sem resposta e a mesma chave e' achada autorizada no Retomar; `fora` diz que o servico
//! esta parado (a pasta nao ganha a NF-e sem resposta, para a contingencia EPEC poder ser oferecida). A pasta de ensaio
//! tambem ganha um cadastro com tres produtos.
//!
//! `--nfce-emissao` e' o mesmo roteiro para a venda do Caixa (NFC-e, modelo 65): `autorizada` (padrao); `rejeitada` recusa a
//! primeira tentativa e autoriza a seguinte com o mesmo numero; `sem-resposta` deixa a primeira sem resposta e o Retomar acha a
//! mesma chave autorizada; `fora` faz o status do servico nao responder na primeira vez, e a venda sai em contingencia off-line
//! (depois a SEFAZ volta e "Fechar o caixa" transmite a mesma nota). Com a `[nfe].uf` configurada, a pasta de ensaio ganha a
//! pasta `nfce/` com uma NFC-e autorizada, uma cancelada, uma off-line dentro do prazo e uma sem resposta. O CSC de ensaio: a
//! demonstracao nao usa o cofre do sistema (o QR Code padrao, versao 3, nao leva CSC); a senha do certificado e' a que a janela
//! pede, como na NF-e.
//!
//! `--nfe-recebidas` e' o roteiro do Ambiente Nacional de mentira para as NF-e RECEBIDAS (as compras: Notas, Recebidas): `normal`
//! (padrao) entrega tres notas novas quando a janela busca, e depois a fila esta em dia; `espera` bloqueia a busca por consultar
//! demais (656) e a tela mostra ate que horas esperar; `vazio` diz que nao ha nada de novo. Com a `[nfe].uf` configurada, a pasta
//! de ensaio ganha tres NF-e recebidas (uma so' com o resumo, uma completa com a ciencia da empresa e uma cancelada pelo emitente)
//! e a resposta a nota (ciencia, confirmacao, desconhecimento, operacao nao realizada) segue o roteiro de `--nfe-evento`
//! (`rejeitado` a recusa com 596, `sem-resposta` perde a primeira tentativa).
//!
//! `--nfse-recebidas` e' o roteiro do ADN de mentira para as NFS-e RECEBIDAS (Notas, Servicos (recebidas)): `normal` (padrao) entrega tres
//! documentos novos quando a janela busca (um servico contratado, uma nota emitida em nome da empresa por outro sistema, com a DPS de
//! numero acima do proximo, e o cancelamento de uma nota que a pasta ja tinha) e depois a fila esta em dia; `espera` faz a pasta de
//! ensaio nascer com a espera de uma hora do ADN (o botao fica desligado ate la); `vazio` diz que nao ha nada de novo. A pasta de
//! ensaio ganha duas NFS-e recebidas (um servico contratado e outro contratado e cancelado). O ADN de mentira so' existe com o
//! CNPJ ou o CPF do emitente configurado.
//!
//! `--nfse-recebidas` e' o roteiro do ADN de mentira para as NFS-e RECEBIDAS (Notas, Servicos (recebidas)): `normal` (padrao) entrega
//! tres documentos novos quando a janela busca (um servico contratado, uma nota emitida em nome da empresa por outro sistema, com a
//! DPS de numero acima do proximo, e o cancelamento de uma nota que a pasta ja tinha) e depois a fila esta em dia; `espera` faz a
//! pasta de ensaio nascer com a espera de uma hora do ADN (o botao fica desligado ate la); `vazio` diz que nao ha nada de novo. A
//! pasta de ensaio ganha duas NFS-e recebidas (um servico contratado e outro contratado e cancelado). O ADN de mentira so' existe
//! com o CNPJ ou o CPF do emitente configurado.
//!
//! `--aguardando` e' o roteiro do assistente de mentira (Pedidos do assistente): `normal` (padrao) semeia a pasta de ensaio com os
//! pedidos que o assistente preparou, criados pela propria camada de aplicacao (a mesma do servidor e do `rustnf mcp`): uma NFS-e em
//! producao restrita, uma NF-e em producao (so' com a `[nfe].uf` configurada), um cancelamento, um pedido ja confirmado, um recusado,
//! um expirado e um que estoura o limite por nota; se o arquivo de ensaio nao tem nenhum `[limites]`, a demonstracao grava nele o
//! teto de R$ 1.000,00 por nota. Confirmar na janela autoriza sem rede, com o emissor de demonstracao. `vazio` nao semeia nada e a
//! tela mostra o estado vazio. A pasta que ja tem pedidos fica como esta.
//!
//! `--cadastros` e' o roteiro dos cadastros de clientes e de servicos (Clientes e servicos): `normal` (padrao) semeia a
//! pasta de ensaio, pela propria camada de aplicacao (a mesma do servidor e do `rustnf mcp`), com quatro clientes (um com CNPJ e
//! endereco completo, um com CPF, um do exterior e um com inscricao estadual, para a NF-e) e tres servicos (um com aliquota do
//! ISS, um com IBS/CBS e um com valor padrao); `vazio` nao semeia nada e a tela mostra o estado vazio. A pasta que ja tem
//! cadastros fica como esta.
//!
//! `--nfe-evento` e' o roteiro da SEFAZ de mentira da NF-e para o cancelamento, a carta de correcao e a inutilizacao:
//! `registrado` (padrao); `rejeitado` recusa (o cancelamento com 501, o prazo; a carta e a inutilizacao com outro
//! codigo); `sem-resposta` deixa a primeira tentativa sem resposta e registra na segunda. Com a `[nfe]` configurada
//! (pelo menos a UF), o programa semeia a pasta de ensaio com tres NF-e: uma autorizada, uma cancelada e uma sem
//! resposta (o "Retomar" a resolve).

use std::process::ExitCode;

#[cfg(windows)]
fn main() -> ExitCode {
    use std::sync::Arc;
    use std::time::Duration;

    use rustnf_gui::demonstracao::{
        cancelamento_do_nome, roteiro_do_nome, EmissorDemonstracao, Ensaio, FabricaDemonstracao,
    };
    use rustnf_gui::demonstracao_agente::{
        com_o_limite_da_demonstracao, roteiro_aguardando_do_nome, semear_aguardando,
        PedidosDoEnsaio, RoteiroAguardando, LIMITE_DA_DEMONSTRACAO,
    };
    use rustnf_gui::demonstracao_cadastros::{
        roteiro_cadastros_do_nome, semear_cadastros, RoteiroCadastros,
    };
    use rustnf_gui::demonstracao_eventos::evento_do_nome;
    use rustnf_gui::demonstracao_nfce::{roteiro_nfce_do_nome, semear_nfce};
    use rustnf_gui::demonstracao_nfe::{
        roteiro_emissao_do_nome, roteiro_nfe_do_nome, semear_com, FabricaNfeDemonstracao,
        RoteiroEmissao, TransporteNfeDemonstracao,
    };
    use rustnf_gui::demonstracao_nfse_recebidas::{
        roteiro_nfse_recebidas_do_nome, semear_nfse_recebidas, AdnDemonstracao,
    };
    use rustnf_gui::demonstracao_recebidas::{roteiro_recebidas_do_nome, semear_recebidas};
    use rustnf_gui::modelo::argumentos::{self, Pedido};
    use rustnf_gui::servicos::Servicos;

    let mut resto = Vec::new();
    let mut resultado = "autorizada".to_string();
    let mut cancelamento = "registrado".to_string();
    let mut evento = "registrado".to_string();
    let mut nfe_evento = "registrado".to_string();
    let mut nfe_emissao = "autorizada".to_string();
    let mut nfce_emissao = "autorizada".to_string();
    let mut nfe_recebidas = "normal".to_string();
    let mut nfse_recebidas = "normal".to_string();
    let mut aguardando = "normal".to_string();
    let mut cadastros = "normal".to_string();
    let mut atraso_ms: u64 = 1200;
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        if a == "--atraso-ms" {
            match args.next().and_then(|v| v.parse().ok()) {
                Some(v) => atraso_ms = v,
                None => {
                    eprintln!("demonstracao: --atraso-ms precisa de um numero");
                    return ExitCode::from(2);
                }
            }
        } else if a == "--cancelamento" {
            match args.next() {
                Some(v) => cancelamento = v,
                None => {
                    eprintln!("demonstracao: --cancelamento precisa de um valor");
                    return ExitCode::from(2);
                }
            }
        } else if a == "--nfe-evento" {
            match args.next() {
                Some(v) => nfe_evento = v,
                None => {
                    eprintln!("demonstracao: --nfe-evento precisa de um valor");
                    return ExitCode::from(2);
                }
            }
        } else if a == "--nfe-emissao" {
            match args.next() {
                Some(v) => nfe_emissao = v,
                None => {
                    eprintln!("demonstracao: --nfe-emissao precisa de um valor");
                    return ExitCode::from(2);
                }
            }
        } else if a == "--nfe-recebidas" {
            match args.next() {
                Some(v) => nfe_recebidas = v,
                None => {
                    eprintln!("demonstracao: --nfe-recebidas precisa de um valor");
                    return ExitCode::from(2);
                }
            }
        } else if a == "--nfse-recebidas" {
            match args.next() {
                Some(v) => nfse_recebidas = v,
                None => {
                    eprintln!("demonstracao: --nfse-recebidas precisa de um valor");
                    return ExitCode::from(2);
                }
            }
        } else if a == "--aguardando" {
            match args.next() {
                Some(v) => aguardando = v,
                None => {
                    eprintln!("demonstracao: --aguardando precisa de um valor");
                    return ExitCode::from(2);
                }
            }
        } else if a == "--cadastros" {
            match args.next() {
                Some(v) => cadastros = v,
                None => {
                    eprintln!("demonstracao: --cadastros precisa de um valor");
                    return ExitCode::from(2);
                }
            }
        } else if a == "--nfce-emissao" {
            match args.next() {
                Some(v) => nfce_emissao = v,
                None => {
                    eprintln!("demonstracao: --nfce-emissao precisa de um valor");
                    return ExitCode::from(2);
                }
            }
        } else if a == "--evento" {
            match args.next() {
                Some(v) => evento = v,
                None => {
                    eprintln!("demonstracao: --evento precisa de um valor");
                    return ExitCode::from(2);
                }
            }
        } else if a == "--resultado" {
            match args.next() {
                Some(v) => resultado = v,
                None => {
                    eprintln!("demonstracao: --resultado precisa de um valor");
                    return ExitCode::from(2);
                }
            }
        } else {
            resto.push(a);
        }
    }
    let Some(roteiro) = roteiro_do_nome(&resultado) else {
        eprintln!("demonstracao: --resultado aceita autorizada, rejeitada ou sem-resposta");
        return ExitCode::from(2);
    };
    let Some(roteiro_do_cancelamento) = cancelamento_do_nome(&cancelamento) else {
        eprintln!("demonstracao: --cancelamento aceita registrado, rejeitado ou sem-resposta");
        return ExitCode::from(2);
    };
    let Some(roteiro_do_evento) = evento_do_nome(&evento) else {
        eprintln!("demonstracao: --evento aceita registrado, rejeitado ou sem-resposta");
        return ExitCode::from(2);
    };
    let Some(roteiro_da_nfe) = roteiro_nfe_do_nome(&nfe_evento) else {
        eprintln!("demonstracao: --nfe-evento aceita registrado, rejeitado ou sem-resposta");
        return ExitCode::from(2);
    };
    let Some(roteiro_da_emissao) = roteiro_emissao_do_nome(&nfe_emissao) else {
        eprintln!("demonstracao: --nfe-emissao aceita autorizada, rejeitada, sem-resposta, fora ou epec-recusada");
        return ExitCode::from(2);
    };
    let Some(roteiro_da_nfce) = roteiro_nfce_do_nome(&nfce_emissao) else {
        eprintln!(
            "demonstracao: --nfce-emissao aceita autorizada, rejeitada, sem-resposta ou fora"
        );
        return ExitCode::from(2);
    };
    let Some(roteiro_das_recebidas) = roteiro_recebidas_do_nome(&nfe_recebidas) else {
        eprintln!("demonstracao: --nfe-recebidas aceita normal, espera ou vazio");
        return ExitCode::from(2);
    };
    let Some(roteiro_das_nfse_recebidas) = roteiro_nfse_recebidas_do_nome(&nfse_recebidas) else {
        eprintln!("demonstracao: --nfse-recebidas aceita normal, espera ou vazio");
        return ExitCode::from(2);
    };
    let Some(roteiro_dos_pedidos) = roteiro_aguardando_do_nome(&aguardando) else {
        eprintln!("demonstracao: --aguardando aceita normal ou vazio");
        return ExitCode::from(2);
    };
    let Some(roteiro_dos_cadastros) = roteiro_cadastros_do_nome(&cadastros) else {
        eprintln!("demonstracao: --cadastros aceita normal ou vazio");
        return ExitCode::from(2);
    };
    let config = match argumentos::interpretar(resto) {
        Ok(Pedido::Abrir { config }) => config,
        Ok(_) => {
            eprintln!("demonstracao: use --config <arquivo> e, se quiser, --resultado <nome>");
            return ExitCode::from(2);
        }
        Err(e) => {
            eprintln!("demonstracao: {e}");
            return ExitCode::from(2);
        }
    };
    let base = Servicos::do_sistema(config);
    // a demonstracao semeia a pasta de notas e regrava o arquivo (o limite de ensaio): com um modelo em producao o
    // arquivo e' o de verdade, e ela nao mexe nele
    if let Ok(carga) = base.carregar() {
        let c = &carga.config;
        let producao = [&c.sefin.ambiente, &c.nfe.ambiente, &c.nfce.ambiente]
            .iter()
            .any(|a| a.trim() == "producao");
        if producao {
            eprintln!(
                "demonstracao: o arquivo de configuracao tem um modelo em producao; a demonstracao so' roda com um arquivo de ensaio (ambientes de teste), porque semeia a pasta de notas e grava o limite de ensaio"
            );
            return ExitCode::from(2);
        }
    }
    // o emissor de demonstracao fala o mesmo ambiente que a configuracao (o selo mostra "Demonstracao" por cima)
    let (ambiente, pasta, documento) = base.carregar().map_or((2, None, None), |carga| {
        let pasta = carga.config.notas.pasta.trim().to_string();
        let e = &carga.config.emitente;
        let documento = if e.cnpj.trim().is_empty() {
            e.cpf.trim()
        } else {
            e.cnpj.trim()
        }
        .to_string();
        (
            carga.ambiente.codigo(),
            (!pasta.is_empty()).then(|| std::path::PathBuf::from(pasta)),
            (!documento.is_empty()).then_some(documento),
        )
    });
    let adn = documento.as_deref().and_then(|d| {
        AdnDemonstracao::novo(ambiente, d, roteiro_das_nfse_recebidas)
            .map_err(|e| eprintln!("demonstracao: o ADN de ensaio nao subiu: {e}"))
            .ok()
    });
    let ensaio = Ensaio {
        cancelamento: roteiro_do_cancelamento,
        evento: roteiro_do_evento,
        pasta,
        recebida_para: documento,
        adn: adn.clone(),
    };
    let emissor = EmissorDemonstracao::com_ensaio(
        ambiente,
        &roteiro,
        ensaio,
        Duration::from_millis(atraso_ms),
    );
    if let Some(chave) = emissor.chave_da_nota_recebida() {
        println!(
            "demonstracao: nota recebida de outro emitente, para Confirmar e Recusar em Consultar: {chave}"
        );
    }
    let nfe = TransporteNfeDemonstracao::novo(roteiro_da_nfe, Duration::from_millis(atraso_ms))
        .com_emissao(roteiro_da_emissao)
        .com_nfce(roteiro_da_nfce)
        .com_recebidas(roteiro_das_recebidas);
    if let Ok(carga) = base.carregar() {
        if !carga.config.nfe.uf.trim().is_empty() {
            match semear_nfce(&carga.config, &nfe) {
                Ok(n) => println!(
                    "demonstracao: NFC-e de ensaio na pasta: autorizada {}, cancelada {}, off-line {}, sem resposta {}",
                    n.autorizada, n.cancelada, n.offline, n.pendente
                ),
                Err(e) => {
                    eprintln!("demonstracao: nao foi possivel semear as NFC-e de ensaio: {e}");
                }
            }
        }
    }
    match base.carregar() {
        Ok(carga) if !carga.config.nfe.uf.trim().is_empty() => match semear_com(
            &carga.config,
            &nfe,
            roteiro_da_emissao != RoteiroEmissao::Fora,
        ) {
            Ok(n) => println!(
                "demonstracao: NF-e de ensaio na pasta: autorizada {}, cancelada {}, sem resposta {}",
                n.autorizada, n.cancelada, n.pendente
            ),
            Err(e) => eprintln!("demonstracao: nao foi possivel semear as NF-e de ensaio: {e}"),
        },
        _ => println!("demonstracao: sem [nfe].uf no arquivo, as NF-e de ensaio nao foram criadas"),
    }
    if let Ok(carga) = base.carregar() {
        if !carga.config.nfe.uf.trim().is_empty() {
            match semear_recebidas(&carga.config, &nfe) {
                Ok(n) => println!(
                    "demonstracao: NF-e recebidas de ensaio na pasta: so' o resumo {}, completa com ciencia {}, cancelada {}; para buscar na janela: {} notas novas",
                    n.resumo,
                    n.completa,
                    n.cancelada,
                    n.novas.len()
                ),
                Err(e) => {
                    eprintln!("demonstracao: nao foi possivel semear as NF-e recebidas de ensaio: {e}");
                }
            }
        }
    }
    if let (Some(adn), Ok(carga)) = (adn.as_ref(), base.carregar()) {
        match semear_nfse_recebidas(&carga.config, adn) {
            Ok(n) => println!(
                "demonstracao: NFS-e recebidas de ensaio na pasta; para buscar na janela: {} notas novas (a emitida fora do programa tem a DPS nº {})",
                n.novos, n.numero_fora
            ),
            Err(e) => {
                eprintln!("demonstracao: nao foi possivel semear as NFS-e recebidas de ensaio: {e}");
            }
        }
    }
    if let Ok(mut carga) = base.carregar() {
        if roteiro_dos_pedidos == RoteiroAguardando::Normal
            && com_o_limite_da_demonstracao(&mut carga.config)
        {
            match base.salvar(&carga.config) {
                Ok(()) => println!(
                    "demonstracao: o arquivo de ensaio ganhou o limite de R$ {LIMITE_DA_DEMONSTRACAO} por nota ([limites])"
                ),
                Err(e) => eprintln!("demonstracao: nao foi possivel gravar o limite de ensaio: {e}"),
            }
        }
        match semear_aguardando(&carga.config, roteiro_dos_pedidos, chrono::Utc::now()) {
            Ok(n) if n == PedidosDoEnsaio::default() => {}
            Ok(n) => println!(
                "demonstracao: pedidos do assistente de ensaio: NFS-e restrita {}, NF-e em producao {}, cancelamento {}, acima do limite {}, confirmado {}, recusado {}, expirado {}",
                n.nfse_restrita, n.nfe_producao, n.cancelamento, n.acima_do_limite, n.confirmado, n.recusado, n.expirado
            ),
            Err(e) => eprintln!("demonstracao: nao foi possivel semear os pedidos do assistente: {e}"),
        }
    }
    if let Ok(carga) = base.carregar() {
        if roteiro_dos_cadastros == RoteiroCadastros::Normal
            && !carga.config.notas.pasta.trim().is_empty()
        {
            match semear_cadastros(&carga.config, roteiro_dos_cadastros) {
                Ok(n) if n.clientes + n.servicos == 0 => {}
                Ok(n) => println!(
                    "demonstracao: cadastros de ensaio: {} clientes e {} servicos",
                    n.clientes, n.servicos
                ),
                Err(e) => eprintln!("demonstracao: nao foi possivel semear os cadastros: {e}"),
            }
        }
    }
    let servicos = base
        .com_fabrica(FabricaDemonstracao::nova(emissor))
        .com_fabrica_nfe(FabricaNfeDemonstracao::nova(nfe));
    rustnf_gui::telas::executar_com(Arc::new(servicos));
    ExitCode::SUCCESS
}

#[cfg(not(windows))]
fn main() -> ExitCode {
    eprintln!("demonstracao: a interface de desktop so' existe para Windows nesta versao.");
    ExitCode::from(2)
}
