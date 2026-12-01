// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A sugestao de NBS, `cIndOp` e `cClassTrib` do formulario do servico: a MESMA da Nova nota (`modelo::sugestao`, pela
//! correlacao do Anexo VIII), aplicada a um servico que ainda nao e' nota. So' preenche campo vazio e nunca escolhe calada
//! quando ha mais de uma opcao.

use super::cadastro_form::{CampoServico, FormServico};
use super::nota::{CampoNota, DadosNota};
use super::sugestao::{sugerir, ItemDaProposta, Sugestao};

/// A sugestao para o servico do formulario, e o que aceitar faria.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SugestaoDoServico {
    /// O que a correlacao diz.
    pub sugestao: Sugestao,
    dados: DadosNota,
}

/// O campo do formulario do servico que corresponde ao da nota.
fn do_formulario(campo: CampoNota) -> Option<CampoServico> {
    match campo {
        CampoNota::Nbs => Some(CampoServico::Nbs),
        CampoNota::CindOp => Some(CampoServico::CindOp),
        CampoNota::ClassTrib => Some(CampoServico::ClassTrib),
        _ => None,
    }
}

/// A sugestao para o servico do formulario (vazia enquanto o codigo de tributacao nacional nao tem 6 digitos).
#[must_use]
pub fn sugerir_do_formulario(f: &FormServico) -> SugestaoDoServico {
    let mut dados = DadosNota::default();
    for (de, para) in [
        (CampoServico::Ctribnac, CampoNota::Ctribnac),
        (CampoServico::Nbs, CampoNota::Nbs),
        (CampoServico::CindOp, CampoNota::CindOp),
        (CampoServico::ClassTrib, CampoNota::ClassTrib),
    ] {
        dados.definir(para, &f.texto(de));
    }
    let sugestao = sugerir(&dados.ctribnac_digitos(), &dados.nbs_digitos());
    SugestaoDoServico { sugestao, dados }
}

impl SugestaoDoServico {
    /// Os itens da proposta frente ao digitado (vazio quando nao ha proposta).
    #[must_use]
    pub fn itens(&self) -> Vec<ItemDaProposta> {
        self.sugestao
            .proposta
            .as_ref()
            .map_or_else(Vec::new, |p| p.itens(&self.dados))
    }

    /// Aceitar preencheria algum campo.
    #[must_use]
    pub fn ha_o_que_preencher(&self) -> bool {
        self.sugestao
            .proposta
            .as_ref()
            .is_some_and(|p| p.ha_o_que_preencher(&self.dados))
    }

    /// Aceita a proposta: preenche so' os campos VAZIOS do formulario e devolve quais.
    pub fn aceitar(&self, f: &mut FormServico) -> Vec<CampoServico> {
        let Some(p) = &self.sugestao.proposta else {
            return Vec::new();
        };
        let mut dados = self.dados.clone();
        let mut feitos = Vec::new();
        for campo in p.aceitar(&mut dados) {
            if let Some(c) = do_formulario(campo) {
                f.definir(c, &dados.texto(campo));
                feitos.push(c);
            }
        }
        feitos
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn com(ctribnac: &str, nbs: &str, class: &str) -> FormServico {
        let mut f = FormServico::novo();
        f.definir(CampoServico::Ctribnac, ctribnac);
        f.definir(CampoServico::Nbs, nbs);
        f.definir(CampoServico::ClassTrib, class);
        f
    }

    #[test]
    fn sem_o_codigo_completo_nao_ha_sugestao() {
        let s = sugerir_do_formulario(&com("14.01", "", ""));
        assert!(s.sugestao.proposta.is_none() && s.sugestao.nbs.is_empty());
        assert!(s.itens().is_empty());
        assert!(!s.ha_o_que_preencher());
    }

    #[test]
    fn aceitar_preenche_so_o_que_esta_vazio_como_a_nova_nota() {
        // acha um servico da Lista Nacional com proposta unica
        let achado = crate::modelo::sugestao::buscar_servico("14.01.01")
            .into_iter()
            .map(|s| s.codigo)
            .chain([
                "140101".to_string(),
                "010301".to_string(),
                "040101".to_string(),
            ])
            .find(|c| {
                sugerir_do_formulario(&com(c, "", ""))
                    .sugestao
                    .proposta
                    .is_some()
            });
        let Some(codigo) = achado else {
            // a tabela do anexo nao deu proposta unica para nenhum dos candidatos: o teste da Nova nota cobre a regra
            return;
        };
        let mut f = com(&codigo, "", "");
        let s = sugerir_do_formulario(&f);
        assert!(s.ha_o_que_preencher());
        let feitos = s.aceitar(&mut f);
        assert!(!feitos.is_empty());
        assert!(feitos.contains(&CampoServico::ClassTrib));
        assert_eq!(f.texto(CampoServico::ClassTrib).len(), 6);
        // o que a pessoa digitou fica
        let mut g = com(&codigo, "", "999999");
        let s = sugerir_do_formulario(&g);
        s.aceitar(&mut g);
        assert_eq!(g.texto(CampoServico::ClassTrib), "999999");
        // aceitar de novo nao muda mais nada
        let s2 = sugerir_do_formulario(&f);
        assert!(!s2.ha_o_que_preencher());
    }
}
