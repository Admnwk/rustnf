// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! As ferramentas das NFS-e recebidas do MCP. Cada uma chama o mesmo metodo de [`Estado`] que a rota `/recebidas`
//! correspondente chama. Os nomes levam `nfse` porque `sincronizar_recebidas` e `listar_recebidas` ja sao das NF-e.

use serde_json::Value;

use super::ferramentas::{argumentos, resultado_estruturado, Ferramenta, Uso};
use super::schemas_recebidas as schemas;
use crate::acesso::{Classe, Contexto};
use crate::erro::Erro;
use crate::http::recebidas::{PedidoChave, PedidoLista, PedidoSincronizar};
use crate::http::Estado;

pub(super) const FERRAMENTAS: [Ferramenta; 3] = [
    Ferramenta {
        nome: "sincronizar_nfse_recebidas",
        titulo: "Baixar as NFS-e recebidas",
        descricao: "Baixa do Ambiente de Dados Nacional as NFS-e em que a empresa (o titular do certificado A1 do servidor) e prestador, tomador ou intermediario, e os eventos delas (como o cancelamento), do ultimo ponto baixado ate o fim da fila, e grava na pasta de notas (recebidas) antes de andar o cursor. SO LE: nenhum evento e registrado e nada e emitido. O ADN manda esperar uma hora depois que a fila esta em dia: antes da hora responde quando tentar (status aguarde), sem chamar a rede. Se uma nota da empresa foi emitida por outro meio com numero de DPS que a pasta nao conhece, devolve um aviso (campo avisos) e nao muda a numeracao.",
        classe: Classe::Leitura,
        uso: Uso::Sincroniza,
        schema: schemas::sincronizacao,
    },
    Ferramenta {
        nome: "listar_nfse_recebidas",
        titulo: "Listar as NFS-e recebidas",
        descricao: "Lista as NFS-e recebidas que estao na pasta de notas (chave, emitente, tomador, valor, competencia, papel da empresa e situacao: autorizada, cancelada ou substituida), da mais recente para a mais antiga. So le a pasta: nao usa a rede.",
        classe: Classe::Leitura,
        uso: Uso::Local,
        schema: schemas::lista,
    },
    Ferramenta {
        nome: "mostrar_nfse_recebida",
        titulo: "Mostrar uma NFS-e recebida",
        descricao: "Mostra uma NFS-e recebida pela chave: a linha do indice, os eventos que a distribuicao entregou e onde esta o XML. So le a pasta: nao usa a rede.",
        classe: Classe::Leitura,
        uso: Uso::Local,
        schema: schemas::chave,
    },
];

/// Executa a ferramenta das NFS-e recebidas `nome`. O pedido com campo desconhecido e' recusado (estrito).
pub(super) async fn rodar(
    nome: &str,
    estado: &Estado,
    ctx: &Contexto,
    args: Value,
) -> Result<Value, Erro> {
    match nome {
        "sincronizar_nfse_recebidas" => {
            let em = estado.emissao.as_ref().ok_or(Erro::Interno)?;
            let p: PedidoSincronizar = argumentos(args)?;
            let s = estado
                .sincronizar_nfse_recebidas(em, &p, ctx.perfil)
                .await?;
            Ok(resultado_estruturado(s.corpo_com_erro(), s.erro.is_some()))
        }
        "listar_nfse_recebidas" => {
            let p: PedidoLista = argumentos(args)?;
            Ok(resultado_estruturado(
                estado.listar_nfse_recebidas(&p)?,
                false,
            ))
        }
        "mostrar_nfse_recebida" => {
            let p: PedidoChave = argumentos(args)?;
            Ok(resultado_estruturado(
                estado.mostrar_nfse_recebida(&p.chave)?,
                false,
            ))
        }
        _ => Err(Erro::Interno),
    }
}
