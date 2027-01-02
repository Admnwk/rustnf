// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! As ferramentas das notas EMITIDAS e do certificado do servidor. Cada uma chama o mesmo metodo de [`Estado`] que a rota
//! `/notas` (ou `/certificado`) correspondente chama. Nenhuma usa a rede.

use serde::Deserialize;
use serde_json::Value;

use super::ferramentas::{argumentos, resultado_estruturado, Ferramenta, Uso};
use super::schemas_emitidas as schemas;
use crate::acesso::Classe;
use crate::erro::Erro;
use crate::http::Estado;

pub(super) const FERRAMENTAS: [Ferramenta; 5] = [
    Ferramenta {
        nome: "listar_notas",
        titulo: "Listar as notas emitidas",
        descricao: "Lista as notas que a empresa EMITIU e estao na pasta de notas, da mais recente para a mais antiga: numero, serie, data, valor, situacao, cliente (documento mascarado) e chave. Escolha o modelo (nfse, nfe ou nfce); periodo, situacao e busca filtram. Vem em paginas: total e' quantas o filtro achou e faltam e' quantas nao vieram (para a pagina seguinte, mande em depois_de a chave da ultima nota; nas faixas inutilizadas, use pular). A nota com ambiente teste ou homologacao nao tem valor fiscal. Para somar o mes use totais_do_mes, nao some a pagina. So' le a pasta: nao usa a rede.",
        classe: Classe::Leitura,
        uso: Uso::Local,
        schema: schemas::lista,
    },
    Ferramenta {
        nome: "totais_do_mes",
        titulo: "Totais do mes",
        descricao: "Responde quanto a empresa faturou num mes: quantas notas de servico (nfse), NF-e e NFC-e, quanto valem as autorizadas e as canceladas (separadas) e o total dos tres. Sem mes, o de hoje. A nota de servico conta pela competencia (por=emissao muda para a data de emissao); a NF-e e a NFC-e, pela emissao. Diga a pessoa os avisos: com homologacao_dentro maior que zero ha nota de teste na soma, que nao e' faturamento. So' le a pasta: nao usa a rede.",
        classe: Classe::Leitura,
        uso: Uso::Local,
        schema: schemas::mes,
    },
    Ferramenta {
        nome: "pacote_do_mes",
        titulo: "Pacote do mes para o contador",
        descricao: "Grava no computador do servidor UM arquivo .zip com os XML, os eventos e a planilha das notas do mes, para mandar ao contador, e devolve onde ele ficou (caminho), os totais e os avisos do que ficou fora ou incompleto: conte os avisos a pessoa. O pacote do mesmo mes e' trocado. Mes sem nota: nao encontrada, e nada e' gravado. Nao envia nada a ninguem e nao usa a rede; quem usa a API HTTP baixa o mesmo arquivo em GET /notas/pacote.",
        classe: Classe::Leitura,
        uso: Uso::Copia,
        schema: schemas::mes,
    },
    Ferramenta {
        nome: "numeros_das_notas",
        titulo: "Numeracao das notas",
        descricao: "O proximo numero de cada modelo (nfse, nfe, nfce) e, na NF-e e na NFC-e, os numeros PULADOS da serie (faixas_puladas): os que nao tem nota e se inutilizam (inutilizar_nfe) se nao vao mais ser usados (em AC, BA e SP nao se inutiliza mais: ficam como estao). Nao reserva nem muda numero. So' le a pasta: nao usa a rede.",
        classe: Classe::Leitura,
        uso: Uso::Local,
        schema: schemas::numeros,
    },
    Ferramenta {
        nome: "mostrar_certificado",
        titulo: "Mostrar o certificado do servidor",
        descricao: "De quem e' o certificado A1 que o servidor usa para assinar, ate quando vale (valido_ate, dias_restantes), se assina hoje (ok) e os avisos, como o vencimento perto. Vencido, nenhuma nota sai. Nunca mostra a chave nem a senha. Nao usa a rede.",
        classe: Classe::Leitura,
        uso: Uso::Local,
        schema: schemas::nada,
    },
];

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SemArgumentos {}

/// Executa a ferramenta `nome`. O pedido com campo desconhecido e' recusado (estrito).
pub(super) async fn rodar(nome: &str, estado: &Estado, args: Value) -> Result<Value, Erro> {
    let v = match nome {
        "listar_notas" => estado.listar_notas(argumentos(args)?).await?,
        "totais_do_mes" => estado.totais_do_mes(argumentos(args)?).await?,
        "pacote_do_mes" => estado.guardar_pacote(argumentos(args)?).await?,
        "numeros_das_notas" => estado.numeros_das_notas(argumentos(args)?).await?,
        "mostrar_certificado" => {
            let SemArgumentos {} = argumentos(args)?;
            estado.mostrar_certificado()?
        }
        _ => return Err(Erro::Interno),
    };
    Ok(resultado_estruturado(v, false))
}
