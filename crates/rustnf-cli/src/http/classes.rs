// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A classe de CADA rota HTTP, num lugar so'. O portao de acesso ([`super::acesso`]) decide por esta tabela; rota que
//! existe e nao esta aqui e' tratada como `Efeito` (so' o perfil `emitir` passa), e um teste le o roteador e falha se
//! alguma rota registrada faltar.

use axum::http::Method;

use crate::acesso::Classe::{self, Cadastro, Decisao, Efeito, Leitura, Livre};

/// `(metodo, padrao, classe)`. `{x}` casa um segmento qualquer.
pub(super) const ROTAS: &[(&str, &str, Classe)] = &[
    ("GET", "/health", Livre),
    ("GET", "/openapi.json", Livre),
    ("POST", "/calcular", Livre),
    ("POST", "/dps/conferir", Livre),
    ("POST", "/dps/montar", Livre),
    ("POST", "/danfse", Livre),
    ("POST", "/mcp", Livre),
    // o endpoint responde 405 (sem fluxo SSE); o portao nao pode trocar o 405 por 401 ou 403
    ("GET", "/mcp", Livre),
    ("DELETE", "/mcp", Livre),
    ("POST", "/nfe/conferir", Livre),
    ("POST", "/nfe/montar", Livre),
    ("POST", "/nfe/danfe", Livre),
    ("GET", "/nfe/ncm", Livre),
    ("GET", "/nfe/explicar/{cstat}", Livre),
    ("POST", "/nfce/danfce", Livre),
    ("POST", "/nfe/emitir", Efeito),
    ("POST", "/nfe/epec", Efeito),
    ("POST", "/nfe/cancelar", Efeito),
    ("POST", "/nfe/corrigir", Efeito),
    ("POST", "/nfe/entrega/comprovar", Efeito),
    ("POST", "/nfe/entrega/insucesso", Efeito),
    ("POST", "/nfe/entrega/cancelar", Efeito),
    ("POST", "/nfe/inutilizar", Efeito),
    ("GET", "/nfe/status", Leitura),
    ("GET", "/nfe/pendentes", Leitura),
    ("POST", "/nfe/pendentes/retomar", Efeito),
    ("GET", "/nfe/recebidas", Leitura),
    ("GET", "/nfe/recebidas/cursor", Leitura),
    ("POST", "/nfe/recebidas/sincronizar", Leitura),
    ("POST", "/nfe/recebidas/baixar", Leitura),
    ("POST", "/nfe/recebidas/manifestar", Efeito),
    ("GET", "/nfe/{chave}", Leitura),
    ("GET", "/recebidas", Leitura),
    ("GET", "/recebidas/cursor", Leitura),
    ("POST", "/recebidas/sincronizar", Leitura),
    ("GET", "/recebidas/{chave}", Leitura),
    ("POST", "/nfce/emitir", Efeito),
    ("POST", "/nfce/cancelar", Efeito),
    ("GET", "/nfce/status", Leitura),
    ("GET", "/nfce/pendentes", Leitura),
    ("POST", "/nfce/pendentes/retomar", Efeito),
    ("GET", "/nfce/{chave}", Leitura),
    ("GET", "/clientes", Leitura),
    ("POST", "/clientes/importar", Cadastro),
    ("GET", "/clientes/{apelido}", Leitura),
    ("PUT", "/clientes/{apelido}", Cadastro),
    ("DELETE", "/clientes/{apelido}", Cadastro),
    ("GET", "/servicos", Leitura),
    ("POST", "/servicos/importar", Cadastro),
    ("GET", "/servicos/{codigo}", Leitura),
    ("PUT", "/servicos/{codigo}", Cadastro),
    ("DELETE", "/servicos/{codigo}", Cadastro),
    ("GET", "/produtos", Leitura),
    ("POST", "/produtos/importar", Cadastro),
    ("GET", "/produtos/{codigo}", Leitura),
    ("PUT", "/produtos/{codigo}", Cadastro),
    ("DELETE", "/produtos/{codigo}", Cadastro),
    ("POST", "/emitir", Efeito),
    ("POST", "/cancelar", Efeito),
    ("GET", "/nfse/{chave}", Leitura),
    ("GET", "/dps/{id}", Leitura),
    ("GET", "/nfse/{chave}/eventos/{tipo}/{sequencia}", Leitura),
    ("POST", "/eventos", Efeito),
    ("GET", "/notas", Leitura),
    ("GET", "/notas/totais", Leitura),
    ("GET", "/notas/pacote", Leitura),
    ("GET", "/notas/numeros", Leitura),
    ("POST", "/notas/atualizar", Leitura),
    ("GET", "/certificado", Leitura),
    ("GET", "/aguardando", Leitura),
    ("GET", "/aguardando/{id}", Leitura),
    ("POST", "/aguardando/{id}/confirmar", Decisao),
    ("POST", "/aguardando/{id}/recusar", Decisao),
    ("GET", "/trilha", Decisao),
    // a prova de que o aviso e' do Stripe e' a assinatura do corpo, conferida na rota
    ("POST", "/webhooks/stripe", Livre),
    ("GET", "/stripe/pendencias", Leitura),
];

fn casa(padrao: &str, caminho: &str) -> Option<usize> {
    let mut literais = 0;
    let mut p = padrao.split('/');
    let mut c = caminho.split('/');
    loop {
        match (p.next(), c.next()) {
            (None, None) => return Some(literais),
            (Some(a), Some(b)) if a.starts_with('{') && !b.is_empty() => {}
            (Some(a), Some(b)) if a == b => literais += 1,
            _ => return None,
        }
    }
}

/// A classe da rota; o padrao com mais segmentos literais ganha (`/nfe/status` antes de `/nfe/{chave}`).
pub(super) fn classe_da_rota(metodo: &Method, caminho: &str) -> Option<Classe> {
    ROTAS
        .iter()
        .filter(|(m, _, _)| *m == metodo.as_str())
        .filter_map(|(_, p, c)| casa(p, caminho).map(|n| (n, *c)))
        .max_by_key(|(n, _)| *n)
        .map(|(_, c)| c)
}

/// O caminho e' de alguma rota, em qualquer metodo.
pub(super) fn conhecida(caminho: &str) -> bool {
    ROTAS.iter().any(|(_, p, _)| casa(p, caminho).is_some())
}

/// O padrao de caminho da rota (para o registro, sem a chave ou o apelido).
pub(super) fn padrao_da_rota(metodo: &Method, caminho: &str) -> Option<&'static str> {
    ROTAS
        .iter()
        .filter(|(m, _, _)| *m == metodo.as_str())
        .filter_map(|(_, p, _)| casa(p, caminho).map(|n| (n, *p)))
        .max_by_key(|(n, _)| *n)
        .map(|(_, p)| p)
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn literal_ganha_do_curinga() {
        assert_eq!(classe_da_rota(&Method::GET, "/nfe/status"), Some(Leitura));
        assert_eq!(classe_da_rota(&Method::GET, "/nfe/CHAVE"), Some(Leitura));
        assert_eq!(
            classe_da_rota(&Method::POST, "/nfe/pendentes/retomar"),
            Some(Efeito)
        );
        assert_eq!(
            classe_da_rota(&Method::GET, "/nfe/pendentes"),
            Some(Leitura)
        );
        assert_eq!(
            classe_da_rota(&Method::POST, "/clientes/importar"),
            Some(Cadastro)
        );
        assert_eq!(
            classe_da_rota(&Method::PUT, "/clientes/Maria"),
            Some(Cadastro)
        );
        assert_eq!(
            classe_da_rota(&Method::GET, "/clientes/Maria"),
            Some(Leitura)
        );
    }

    /// A rota errada (que pode levar um CPF) nao vai para o log, com ou sem token.
    #[test]
    fn a_rota_errada_nao_e_conhecida() {
        for certa in ["/emitir", "/nfe/status", "/aguardando/ID/confirmar"] {
            assert!(conhecida(certa), "{certa}");
        }
        for errada in ["/cliente/12345678909", "/", "/emitir/12345678909"] {
            assert!(!conhecida(errada), "{errada}");
        }
    }

    #[test]
    fn rota_fora_da_tabela_nao_tem_classe() {
        assert_eq!(classe_da_rota(&Method::GET, "/nada"), None);
        assert_eq!(classe_da_rota(&Method::DELETE, "/emitir"), None);
        assert_eq!(classe_da_rota(&Method::GET, "/aguardando/"), None);
    }

    #[test]
    fn toda_rota_do_roteador_esta_na_tabela() {
        // le o proprio roteador: cada `.route("...")` tem de ter pelo menos uma linha na tabela com o MESMO padrao
        let fonte = include_str!("mod.rs");
        let mut achadas = 0;
        for trecho in fonte.split(".route(").skip(1) {
            let Some(inicio) = trecho.trim_start().strip_prefix('"') else {
                continue;
            };
            let Some(fim) = inicio.find('"') else {
                continue;
            };
            let padrao = &inicio[..fim];
            assert!(
                ROTAS.iter().any(|(_, p, _)| *p == padrao),
                "a rota {padrao} nao tem classe em http/classes.rs"
            );
            achadas += 1;
        }
        assert!(achadas >= 50, "li so' {achadas} rotas do roteador");
    }

    #[test]
    fn toda_linha_da_tabela_e_de_uma_rota_do_roteador() {
        let fonte = include_str!("mod.rs");
        for (_, p, _) in ROTAS {
            assert!(
                fonte.contains(&format!(".route(\"{p}\"")) || fonte.contains(&format!("\"{p}\",")),
                "a tabela tem {p}, que o roteador nao registra"
            );
        }
    }
}
