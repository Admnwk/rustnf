// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O que se faz com a pasta de notas da NF-e alem de guardar: o filtro da lista, a lista em CSV, a copia dos XML para
//! outra pasta e o indice refeito a partir dos arquivos guardados.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use rustnf::nfe::cstat::{AUTORIZADA, DENEGADA};
use rustnf::nfe::sefaz::resposta_evento::ler_proc_evento;
use rustnf::nfe::sefaz::{protocolo_epec_danfe, DesfechoEvento, ResultadoEvento};

use super::super::filtro::{chave_dfe_da_busca, codigo_da_busca, dia, dia_valido, sem_acento};
use super::super::manutencao::{campo, subpastas};
use super::super::{ErroNotas, Reindexado};
use super::{
    chave_do_modelo, gravar_json, EventoGuardado, Indice, Inutilizacao, NotasNfe, Registro,
    Situacao, INUTILIZACAO,
};
use crate::atomico;

/// O nome da copia do indice que [`NotasNfe::reindexar`] deixa na pasta antes de gravar o novo.
pub const INDICE_ANTERIOR: &str = "indice.anterior.json";
/// Quem substituiu quem (o EPEC no lugar da nota sem resposta), fora do indice.
const SUBSTITUICOES: &str = "substituicoes.json";
/// `tpEvento` do cancelamento.
const CANCELAMENTO: &str = "110111";
/// As canceladas que nenhum evento guardado diz (so' a consulta mostrou), fora do indice.
const CANCELADAS_SEM_EVENTO: &str = "canceladas.json";
/// O nome da copia do indice ilegivel que [`NotasNfe::reindexar`] substituiu (a [`INDICE_ANTERIOR`] fica como estava).
pub const INDICE_ILEGIVEL: &str = "indice.ilegivel.json";
/// O nome da lista que [`NotasNfe::exportar`] grava junto dos XML.
pub const LISTA_CSV: &str = "notas.csv";
/// Teto de leitura de um XML ao refazer o indice: 16 MiB.
const LIMITE_XML: u64 = 16 * 1024 * 1024;

const TITULOS: &str =
    "emissao;serie;numero;valor;situacao;ambiente;protocolo;destinatario_documento;destinatario_nome;chave";

/// Quais notas interessam. Sem nada preenchido, todas.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Filtro {
    de: Option<String>,
    ate: Option<String>,
    situacao: Option<Situacao>,
    palavras: Vec<String>,
    /// A chave de acesso colada na busca (inteira, com a pontuacao que tiver, ou um trecho comprido).
    chave: Option<String>,
}

impl Filtro {
    /// O filtro de um periodo (`de` e `ate` em `AAAA-MM-DD`, os dois inclusive), de uma situacao e de uma busca: todas as
    /// palavras, em qualquer ordem, no nome do destinatario (sem acento), no CPF/CNPJ dele, no numero ou na chave.
    ///
    /// # Errors
    ///
    /// [`ErroNotas::DataInvalida`] se `de` ou `ate` nao for `AAAA-MM-DD`.
    pub fn novo(
        de: Option<&str>,
        ate: Option<&str>,
        situacao: Option<Situacao>,
        busca: &str,
    ) -> Result<Self, ErroNotas> {
        Ok(Self {
            de: dia(de)?,
            ate: dia(ate)?,
            situacao,
            palavras: sem_acento(busca)
                .split_whitespace()
                .map(String::from)
                .collect(),
            chave: chave_dfe_da_busca(busca),
        })
    }

    /// O filtro das notas de um mes (`AAAA-MM`).
    ///
    /// # Errors
    ///
    /// [`ErroNotas::DataInvalida`] se `mes` nao for `AAAA-MM`.
    pub fn do_mes(mes: &str) -> Result<Self, ErroNotas> {
        let mes = mes.trim();
        let primeiro = format!("{mes}-01");
        if mes.len() != 7 || !dia_valido(&primeiro) {
            return Err(ErroNotas::DataInvalida);
        }
        Ok(Self {
            de: Some(primeiro),
            ate: Some(format!("{mes}-31")),
            ..Self::default()
        })
    }

    /// A nota passa no filtro.
    #[must_use]
    pub fn aceita(&self, r: &Registro) -> bool {
        let dia = r.emissao.get(..10).unwrap_or(&r.emissao);
        if self.de.as_deref().is_some_and(|de| dia < de)
            || self.ate.as_deref().is_some_and(|ate| dia > ate)
            || self.situacao.is_some_and(|s| s != r.situacao)
        {
            return false;
        }
        if (self.chave.as_deref()).is_some_and(|c| r.chave.contains(c)) {
            return true;
        }
        let nome = sem_acento(&r.destinatario_nome);
        let numeros = format!(
            "{} {} {}",
            codigo_da_busca(&r.destinatario_documento),
            codigo_da_busca(&r.numero),
            r.chave
        );
        self.palavras.iter().all(|p| {
            let codigo = codigo_da_busca(p);
            nome.contains(p.as_str()) || (!codigo.is_empty() && numeros.contains(&codigo))
        })
    }

    /// As notas da lista que passam no filtro, na ordem em que vieram.
    #[must_use]
    pub fn aplicar(&self, notas: Vec<Registro>) -> Vec<Registro> {
        notas.into_iter().filter(|r| self.aceita(r)).collect()
    }
}

/// As notas em CSV para planilha: separador `;`, valor com virgula decimal, data `AAAA-MM-DD`, uma linha de titulos e
/// fim de linha CRLF.
#[must_use]
pub fn csv(registros: &[Registro]) -> String {
    let mut saida = format!("{TITULOS}\r\n");
    for r in registros {
        let linha = [
            r.emissao.get(..10).unwrap_or(&r.emissao).to_string(),
            r.serie.clone(),
            r.numero.clone(),
            r.valor.replace('.', ","),
            r.situacao.texto().to_string(),
            r.ambiente.clone(),
            r.protocolo.clone(),
            r.destinatario_documento.clone(),
            r.destinatario_nome.clone(),
            r.chave.clone(),
        ]
        .map(|c| campo(&c))
        .join(";");
        saida.push_str(&linha);
        saida.push_str("\r\n");
    }
    saida
}

/// O que [`NotasNfe::exportar`] fez.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Exportadas {
    /// Quantos XML foram copiados (notas e eventos).
    pub copiadas: usize,
    /// As chaves das notas da lista que nao tem nenhum XML na pasta (constam da lista, sem o arquivo).
    pub sem_xml: Vec<String>,
}

fn entre<'a>(texto: &'a str, abre: &str, fecha: &str) -> Option<&'a str> {
    let i = texto.find(abre)? + abre.len();
    let f = texto[i..].find(fecha)?;
    Some(&texto[i..i + f])
}

/// O protocolo do EPEC como o DANFE o imprime, a partir do `procEventoNFe` guardado: o mesmo calculo da biblioteca.
pub(crate) fn protocolo_epec(proc_evento: &str) -> Option<String> {
    let lido = ler_proc_evento(proc_evento).ok()?;
    let r = ResultadoEvento {
        desfecho: DesfechoEvento::Registrado {
            cstat: lido.registro.cstat.clone(),
            motivo: lido.registro.motivo.clone(),
            protocolo: lido.registro.protocolo.clone(),
            fora_do_prazo: false,
        },
        chave: lido.chave.clone(),
        tp_evento: lido.tp_evento.clone(),
        seq: lido.seq.unwrap_or(1),
        autorizador: String::new(),
        xml_enviado: String::new(),
        xml_retorno: String::new(),
        proc_evento: Some(proc_evento.to_string()),
        recuperado: false,
        ja_registrado: false,
        frase: String::new(),
        detalhe: String::new(),
    };
    protocolo_epec_danfe(&r).ok()
}

impl NotasNfe {
    /// Copia para `destino` o XML de cada nota de `registros` (o `nfeProc`, ou a NF-e assinada se a nota so' tem ela) e os
    /// eventos dela, e grava la a lista em CSV ([`LISTA_CSV`]). Nada sai da pasta de notas: sao copias.
    ///
    /// # Errors
    ///
    /// [`ErroNotas::Gravacao`] se nao der para criar a pasta de destino ou gravar nela; [`ErroNotas::Leitura`] se um arquivo da
    /// nota existe e nao se le.
    pub fn exportar(
        &self,
        registros: &[Registro],
        destino: &Path,
    ) -> Result<Exportadas, ErroNotas> {
        crate::disco::create_dir_all(destino).map_err(|_| ErroNotas::Gravacao)?;
        let mut saida = Exportadas::default();
        for r in registros {
            let mut copias = vec![self.caminho(r, "procNFe.xml")?];
            let tem_proc = crate::disco::ha(&copias[0]).map_err(|_| ErroNotas::Leitura)?;
            if !tem_proc && !r.outro_conteudo {
                copias = vec![self.caminho_da_assinada(r)?];
            }
            for e in &r.eventos {
                copias.push(self.caminho_do_evento(r, &e.tipo, e.sequencia)?);
            }
            let mut achou = false;
            for origem in &copias {
                let nome = origem.file_name().ok_or(ErroNotas::Gravacao)?;
                let lido = crate::disco::bytes_se_ha(origem).map_err(|_| ErroNotas::Leitura)?;
                let Some(bytes) = lido else {
                    continue;
                };
                atomico::gravar(&destino.join(nome), &bytes).map_err(|_| ErroNotas::Gravacao)?;
                saida.copiadas += 1;
                achou = true;
            }
            // so' os eventos foram: o XML da nota falta
            if !achou || (r.outro_conteudo && !tem_proc) {
                saida.sem_xml.push(r.chave.clone());
            }
        }
        atomico::gravar(&destino.join(LISTA_CSV), csv(registros).as_bytes())
            .map_err(|_| ErroNotas::Gravacao)?;
        Ok(saida)
    }

    fn ler_arquivo(caminho: &Path) -> Result<Option<String>, ErroNotas> {
        super::super::xml_se_ha(caminho, LIMITE_XML)
    }

    /// A linha de um `nfeProc` (`xml`) guardado em `caminho`, se for uma NF-e legivel, com a chave do nome do arquivo, na pasta do
    /// mes dela e com um protocolo que autoriza ou denega.
    fn registro_do_proc(&self, xml: &str, caminho: &Path, chave: &str) -> Option<Registro> {
        let nfe = rustnf::nfe::ler(xml.as_bytes()).ok()?;
        let prot = nfe.protocolo.as_ref()?;
        let situacao = if AUTORIZADA.contains(&prot.cstat.as_str()) {
            Situacao::Autorizada
        } else if DENEGADA.contains(&prot.cstat.as_str()) {
            Situacao::Denegada
        } else {
            return None;
        };
        let r = Registro {
            protocolo: prot.numero.clone(),
            cstat: prot.cstat.clone(),
            ..Registro::da_nfe(&nfe, situacao)
        };
        (r.chave == chave && self.caminho(&r, "procNFe.xml").ok()? == caminho).then_some(r)
    }

    /// A linha de uma NF-e assinada (`xml`) guardada em `caminho` (pendente).
    fn registro_da_assinada(&self, xml: &str, caminho: &Path, chave: &str) -> Option<Registro> {
        let nfe = rustnf::nfe::ler(xml.as_bytes()).ok()?;
        let r = Registro::da_nfe(&nfe, Situacao::Pendente);
        (r.chave == chave && self.caminho_da_assinada(&r).ok()? == caminho).then_some(r)
    }

    /// O par (nota, a que tomou o lugar dela) tambem num arquivo ao lado: nenhum XML o diz, e com o indice sumido ou estragado a
    /// retomada reenviaria a nota ja' substituida, e a venda teria duas. So' grava quando ha' par novo.
    pub(super) fn gravar_as_substituicoes(&self, indice: &Indice) -> Result<(), ErroNotas> {
        let caminho = self.pasta.join(SUBSTITUICOES);
        let mut pares: BTreeMap<String, (String, String)> = match super::super::ler_json(&caminho) {
            Err(ErroNotas::Leitura) => return Err(ErroNotas::Leitura),
            // CALADO-OK: estragado, refaz-se do indice, que e' quem vale
            lido => lido.unwrap_or_default(),
        };
        let antes = pares.clone();
        // o par da nota que nao esta no indice fica: com o indice sumido, so' este arquivo o sabe
        for r in &indice.notas {
            if r.substituida_por.is_empty() && r.substitui.is_empty() {
                pares.remove(&r.chave);
            } else {
                pares.insert(
                    r.chave.clone(),
                    (r.substituida_por.clone(), r.substitui.clone()),
                );
            }
        }
        if pares == antes {
            return Ok(());
        }
        gravar_json(&caminho, &pares)
    }

    /// A cancelada sem o evento guardado (o protocolo e o `cStat` dela) tambem num arquivo ao lado: os XML dizem que ela vale, e com o
    /// indice sumido ou estragado ela voltaria autorizada. So' grava quando muda.
    pub(super) fn gravar_as_canceladas_sem_evento(&self, indice: &Indice) -> Result<(), ErroNotas> {
        let caminho = self.pasta.join(CANCELADAS_SEM_EVENTO);
        let mut canceladas: BTreeMap<String, (String, String)> =
            match super::super::ler_json(&caminho) {
                Err(ErroNotas::Leitura) => return Err(ErroNotas::Leitura),
                // CALADO-OK: estragado, refaz-se do indice, que e' quem vale
                lido => lido.unwrap_or_default(),
            };
        let antes = canceladas.clone();
        // a que nao esta' no indice fica: com ele sumido, so' este arquivo a sabe
        for r in &indice.notas {
            let sem_evento = r.situacao == Situacao::Cancelada
                && !r.eventos.iter().any(|e| e.tipo == CANCELAMENTO);
            if sem_evento {
                canceladas.insert(r.chave.clone(), (r.protocolo.clone(), r.cstat.clone()));
            } else {
                canceladas.remove(&r.chave);
            }
        }
        if canceladas == antes {
            return Ok(());
        }
        gravar_json(&caminho, &canceladas)
    }

    /// Refaz o `indice.json` a partir dos arquivos guardados: serve quando o indice se perdeu ou ficou ilegivel. O indice
    /// que havia fica copiado ao lado ([`INDICE_ANTERIOR`]). A situacao sai dos arquivos (o `nfeProc` autoriza ou denega, o
    /// evento 110111 cancela, o 110140 sem `nfeProc` e' EPEC, a NF-e assinada so' e' pendente); o que nao esta nos arquivos
    /// (quantas consultas a retomada fez) vem do indice anterior, quando ele ainda e' legivel. A numeracao (`estado.json`)
    /// nao muda.
    ///
    /// # Errors
    ///
    /// [`ErroNotas::Leitura`], [`ErroNotas::Gravacao`] ou [`ErroNotas::Bloqueada`].
    pub fn reindexar(&self) -> Result<Reindexado, ErroNotas> {
        // sem separar o `estado.json` de antes: isso olha o indice, e aqui ele pode ser o ilegivel
        let _trava = super::super::trava::Trava::obter(&self.pasta)?;
        let anterior = self.indice_do_arquivo();
        // o que nao se le' agora pode estar bom: refazer sem ele perderia o que so' ele sabe
        if let Err(e @ (ErroNotas::Leitura | ErroNotas::MaisNovo)) = anterior {
            return Err(e);
        }
        let mut feito = Reindexado {
            indice_ilegivel: anterior.is_err(),
            ..Reindexado::default()
        };
        // com o indice ilegivel, o que os XML nao dizem (a substituicao, as tentativas) vem da copia que a reindexacao
        // anterior deixou, se ela se le (antes ficava em branco, e a retomada reenviaria a pendente ja substituida)
        let anterior = match anterior {
            Ok(i) => i,
            Err(_) => match super::super::ler_json(&self.pasta.join(INDICE_ANTERIOR)) {
                Err(ErroNotas::Leitura) => return Err(ErroNotas::Leitura),
                // CALADO-OK: a copia estragada nao diz nada, e o indice sai so' dos XML (`indice_ilegivel` vai na resposta)
                copia => copia.unwrap_or_default(),
            },
        };
        let substituicoes: BTreeMap<String, (String, String)> =
            match super::super::ler_json(&self.pasta.join(SUBSTITUICOES)) {
                Err(ErroNotas::Leitura) => return Err(ErroNotas::Leitura),
                Ok(lido) => lido,
                // estragado, vale o que a lista anterior disser. Ele so' nasce quando ha' par, e a lista com par o refaz: se ela nao
                // tem nenhum, perdeu-os, e quem a refez tem de saber
                Err(_) => {
                    feito.substituicoes_perdidas = feito.indice_ilegivel
                        || (anterior.notas.iter())
                            .all(|r| r.substituida_por.is_empty() && r.substitui.is_empty());
                    BTreeMap::new()
                }
            };
        let canceladas: BTreeMap<String, (String, String)> =
            match super::super::ler_json(&self.pasta.join(CANCELADAS_SEM_EVENTO)) {
                Err(ErroNotas::Leitura) => return Err(ErroNotas::Leitura),
                Ok(lido) => lido,
                // como o das substituicoes: se a lista anterior tambem nao sabe de nenhuma, quem a refez tem de saber
                Err(_) => {
                    feito.canceladas_perdidas = feito.indice_ilegivel
                        || (anterior.notas.iter()).all(|r| r.situacao != Situacao::Cancelada);
                    BTreeMap::new()
                }
            };
        let mut notas: BTreeMap<String, Registro> = BTreeMap::new();
        let mut assinadas: Vec<(String, PathBuf)> = Vec::new();
        let mut eventos: Vec<(String, EventoGuardado, String)> = Vec::new();
        for ano in subpastas(&self.pasta, 4)? {
            for mes in subpastas(&ano, 2)? {
                for entrada in crate::disco::read_dir(&mes).map_err(|_| ErroNotas::Leitura)? {
                    let caminho = entrada.map_err(|_| ErroNotas::Leitura)?.path();
                    let nome = caminho
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    if nome.starts_with('.') || !nome.ends_with(".xml") {
                        continue;
                    }
                    if let Some(c) = nome.strip_suffix("-procNFe.xml") {
                        // o arquivo alheio nem se abre: preso, ele pararia o indice inteiro
                        let Ok(c) = self.chave(c) else {
                            feito.ignorados += 1;
                            continue;
                        };
                        let xml = Self::ler_arquivo(&caminho)?;
                        match xml.and_then(|xml| self.registro_do_proc(&xml, &caminho, c)) {
                            Some(r) => {
                                notas.insert(r.chave.clone(), r);
                            }
                            None => feito.ignorados += 1,
                        }
                    } else if let Some(c) = nome.strip_suffix("-NFe.xml") {
                        assinadas.push((c.to_string(), caminho));
                    } else if let Some(e) = evento_do_arquivo(&nome, &caminho, self.modelo)? {
                        eventos.push(e);
                    } else {
                        feito.ignorados += 1;
                    }
                }
            }
        }
        for (c, caminho) in assinadas {
            let Ok(c) = self.chave(&c) else {
                feito.ignorados += 1;
                continue;
            };
            let xml = Self::ler_arquivo(&caminho)?;
            match xml.and_then(|xml| self.registro_da_assinada(&xml, &caminho, c)) {
                Some(r) => {
                    notas.entry(r.chave.clone()).or_insert(r);
                }
                None => feito.ignorados += 1,
            }
        }
        for (chave, ev, proc) in eventos {
            let Some(r) = notas.get_mut(&chave) else {
                feito.ignorados += 1;
                continue;
            };
            r.eventos.push(ev.clone());
            match ev.tipo.as_str() {
                CANCELAMENTO => r.situacao = Situacao::Cancelada,
                "110140" => {
                    if r.situacao == Situacao::Pendente {
                        r.situacao = Situacao::Epec;
                    }
                    r.protocolo_epec = protocolo_epec(&proc).unwrap_or_default();
                }
                _ => {}
            }
        }
        let com_xml: std::collections::BTreeSet<String> = notas.keys().cloned().collect();
        for r in notas.values_mut() {
            r.eventos
                .sort_by(|a, b| (&a.tipo, a.sequencia).cmp(&(&b.tipo, b.sequencia)));
            if let Some(a) = anterior.notas.iter().find(|a| a.chave == r.chave) {
                (r.desde, r.tentativas, r.ultima) = (a.desde, a.tentativas, a.ultima);
                // so' o indice sabe que a SEFAZ tem a nota com outro conteudo (a pasta so' tem a assinada). Sem ele, a nota
                // volta como pendente, e a consulta da retomada acha isso de novo
                if a.outro_conteudo && r.protocolo.is_empty() {
                    if r.situacao != Situacao::Cancelada {
                        r.situacao = a.situacao;
                    }
                    r.protocolo.clone_from(&a.protocolo);
                    r.cstat.clone_from(&a.cstat);
                    r.outro_conteudo = true;
                }
                // a cancelada ou denegada que so' a consulta mostrou, sem o evento ou sem o `nfeProc`, nao tem arquivo que o diga:
                // so' o indice sabe. A assinada sozinha a traria como pendente, e o `nfeProc` da cancelada, como autorizada
                let final_do_indice = match a.situacao {
                    Situacao::Cancelada => matches!(
                        r.situacao,
                        Situacao::Autorizada | Situacao::Pendente | Situacao::Epec
                    ),
                    Situacao::Denegada => {
                        matches!(r.situacao, Situacao::Pendente | Situacao::Epec)
                    }
                    _ => false,
                };
                if final_do_indice {
                    r.situacao = a.situacao;
                    if r.protocolo.is_empty() {
                        r.protocolo.clone_from(&a.protocolo);
                    }
                    r.cstat.clone_from(&a.cstat);
                }
                // a substituicao nao esta em nenhum XML: so' o indice a sabe, e sem ela a retomada reenviaria a pendente
                r.substituida_por.clone_from(&a.substituida_por);
                r.substitui.clone_from(&a.substitui);
                r.nao_consta_desde = a.nao_consta_desde;
                // o EPEC cuja resposta se perdeu nao tem arquivo: so' o indice sabe dele (`marcar_epec`)
                if r.situacao == Situacao::Pendente && a.situacao == Situacao::Epec {
                    r.situacao = Situacao::Epec;
                    r.protocolo_epec.clone_from(&a.protocolo_epec);
                }
                if r.situacao == Situacao::Pendente {
                    r.cstat.clone_from(&a.cstat);
                    r.prazo = a.prazo;
                }
                // sem a recusa, a correcao da off-line e da nota em EPEC nao teria o que corrigir
                if matches!(r.situacao, Situacao::Pendente | Situacao::Epec) {
                    r.recusa.clone_from(&a.recusa);
                    r.ja_recusada = a.ja_recusada;
                }
            }
            // a cancelada sem evento, com o indice perdido: o `nfeProc` dela so' diz que um dia valeu
            if let Some((protocolo, cstat)) = canceladas.get(&r.chave) {
                if !matches!(r.situacao, Situacao::Cancelada | Situacao::Denegada) {
                    r.situacao = Situacao::Cancelada;
                    if r.protocolo.is_empty() {
                        r.protocolo.clone_from(protocolo);
                    }
                    r.cstat.clone_from(cstat);
                }
            }
            if let Some((por, de)) = substituicoes.get(&r.chave) {
                // o EPEC que nao chegou a ser guardado nao substitui nada
                if r.substituida_por.is_empty() && com_xml.contains(por) {
                    r.substituida_por.clone_from(por);
                }
                if r.substitui.is_empty() {
                    r.substitui.clone_from(de);
                }
            }
            if r.situacao == Situacao::Cancelada {
                feito.canceladas += 1;
            }
        }
        feito.notas = notas.len();
        let inutilizacoes = self.inutilizacoes_dos_arquivos(&mut feito)?;

        let caminho_do_indice = self.pasta.join(super::INDICE);
        let bytes =
            crate::disco::bytes_se_ha(&caminho_do_indice).map_err(|_| ErroNotas::Leitura)?;
        if let Some(bytes) = bytes {
            // o ilegivel vai para outro nome: nao apaga a copia boa da vez anterior
            let copia = if feito.indice_ilegivel {
                INDICE_ILEGIVEL
            } else {
                INDICE_ANTERIOR
            };
            atomico::gravar(&self.pasta.join(copia), &bytes).map_err(|_| ErroNotas::Gravacao)?;
        }
        let mut novo = Indice {
            versao: 1,
            notas: notas.into_values().collect(),
            inutilizacoes,
        };
        novo.notas
            .sort_by(|a, b| (&a.emissao, &a.chave).cmp(&(&b.emissao, &b.chave)));
        // refeito o indice, os arquivos ao lado dele acompanham: o que estava ilegivel volta inteiro
        self.gravar_as_canceladas_sem_evento(&novo)?;
        gravar_json(&caminho_do_indice, &novo)?;
        Ok(feito)
    }

    fn inutilizacoes_dos_arquivos(
        &self,
        feito: &mut Reindexado,
    ) -> Result<Vec<Inutilizacao>, ErroNotas> {
        let raiz = self.pasta.join(INUTILIZACAO);
        let mut saida = Vec::new();
        if !crate::disco::ha(&raiz).map_err(|_| ErroNotas::Leitura)? {
            return Ok(saida);
        }
        for ano in subpastas(&raiz, 4)? {
            let ano_txt = ano
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            for entrada in crate::disco::read_dir(&ano).map_err(|_| ErroNotas::Leitura)? {
                let caminho = entrada.map_err(|_| ErroNotas::Leitura)?.path();
                let nome = caminho
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                let Some(base) = nome.strip_suffix("-procInutNFe.xml") else {
                    continue;
                };
                // o arquivo alheio nem se abre: preso, ele pararia o indice inteiro
                let Some(do_nome) = nome_da_faixa(base) else {
                    feito.ignorados += 1;
                    continue;
                };
                let xml = Self::ler_arquivo(&caminho)?;
                match xml.and_then(|xml| faixa_do_arquivo(do_nome, &ano_txt, &xml)) {
                    Some(f) => saida.push(f),
                    None => feito.ignorados += 1,
                }
            }
        }
        Ok(saida)
    }
}

/// `<chave>-<tipo>-<seq>-procEventoNFe.xml` -> a chave, o evento lido do arquivo e o texto dele.
fn evento_do_arquivo(
    nome: &str,
    caminho: &Path,
    modelo: &str,
) -> Result<Option<EventoLido>, ErroNotas> {
    let Some(do_nome) = nome_do_evento(nome, modelo) else {
        return Ok(None);
    };
    let texto = NotasNfe::ler_arquivo(caminho)?;
    Ok(texto.and_then(|texto| evento_do_texto(do_nome, texto)))
}

/// A chave, o tipo e a sequencia que o nome do arquivo diz.
fn nome_do_evento<'a>(nome: &'a str, modelo: &str) -> Option<(&'a str, &'a str, u32)> {
    let mut partes = nome.strip_suffix("-procEventoNFe.xml")?.split('-');
    let (chave, tipo, seq) = (partes.next()?, partes.next()?, partes.next()?);
    chave_do_modelo(chave, modelo).ok()?;
    let sequencia = seq.parse().ok()?;
    partes.next().is_none().then_some((chave, tipo, sequencia))
}

/// A chave, o evento e o texto do arquivo.
type EventoLido = (String, EventoGuardado, String);

fn evento_do_texto(
    (chave, tipo, sequencia): (&str, &str, u32),
    texto: String,
) -> Option<EventoLido> {
    let lido = ler_proc_evento(&texto).ok()?;
    (lido.tp_evento == tipo && lido.chave == chave).then(|| {
        (
            chave.to_string(),
            EventoGuardado {
                tipo: tipo.to_string(),
                sequencia,
                protocolo: lido.registro.protocolo,
            },
            texto,
        )
    })
}

/// O ambiente que o `ProcInutNFe` guardado diz (`tpAmb` 2 = homologacao). Vazio = nao ha o arquivo: conta como producao
/// (o numero fica gasto onde ele vale), mas o indice nao guarda isso como certo, e a proxima leitura pergunta de novo.
pub(super) fn ambiente_do_xml(caminho: &Path) -> Result<&'static str, ErroNotas> {
    // CALADO-OK: sem o arquivo nao ha quem diga o ambiente
    Ok(NotasNfe::ler_arquivo(caminho)?.map_or("", |x| ambiente_do_texto(&x)))
}

fn ambiente_do_texto(xml: &str) -> &'static str {
    if entre(xml, "<tpAmb>", "</tpAmb>") == Some("2") {
        "homologacao"
    } else {
        "producao"
    }
}

/// `<serie>-<inicio>-<fim>` do nome do arquivo (o de homologacao leva a marca no fim).
fn nome_da_faixa(base: &str) -> Option<(&str, u64, u64)> {
    let mut partes = base
        .strip_suffix(super::FAIXA_DE_TESTE)
        .unwrap_or(base)
        .split('-');
    let serie = partes.next()?;
    let inicio = partes.next()?.parse().ok()?;
    let fim = partes.next()?.parse().ok()?;
    (partes.next().is_none() && fim >= inicio).then_some((serie, inicio, fim))
}

/// A faixa que o nome diz, mais o `Id`, o `tpAmb` e o `nProt` do que esta dentro.
fn faixa_do_arquivo(
    (serie, inicio, fim): (&str, u64, u64),
    ano: &str,
    texto: &str,
) -> Option<Inutilizacao> {
    let id = entre(texto, "<infInut Id=\"", "\"")?.to_string();
    let protocolo = entre(texto, "<nProt>", "</nProt>")
        .unwrap_or_default()
        .to_string();
    Some(Inutilizacao {
        id,
        serie: serie.to_string(),
        inicio,
        fim,
        ano: ano.to_string(),
        ambiente: ambiente_do_texto(texto).into(),
        protocolo,
        situacao: Situacao::Inutilizada,
    })
}
