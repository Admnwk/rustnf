// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `inputSchema` (JSON Schema 2020-12) das ferramentas dos cadastros de clientes, de servicos e de produtos, e os campos que o pedido
//! de emissao ganha para usar o cadastro. As descricoes sao escritas para quem le o schema para decidir o que mandar:
//! um agente de IA.

use serde_json::{json, Map, Value};

fn texto(descricao: &str) -> Value {
    json!({"type": "string", "description": descricao})
}

fn objeto(descricao: &str, propriedades: Vec<(&str, Value)>) -> Value {
    let props: Map<String, Value> = propriedades
        .into_iter()
        .map(|(k, v)| (k.to_string(), v))
        .collect();
    json!({"type": "object", "description": descricao, "properties": props, "additionalProperties": false})
}

const DESCRICAO_DO_CLIENTE: &str = "Cliente cadastrado, no lugar do tomador. Informe o apelido (o melhor), o CPF/CNPJ ou parte do nome, por exemplo \"padaria\". O programa NUNCA escolhe: se a referencia casar com mais de um cliente, o pedido e' recusado com a lista dos candidatos e voce deve repetir com o apelido exato; se nao casar com nenhum, cadastre o cliente (gravar_cliente) antes. Nao use junto com tomador.";

/// Os dois campos do pedido da NFS-e que usam o cadastro: o `cliente` e o `servico` (em texto, ou em objeto com o `codigo`).
fn propriedades_do_pedido(dps: &Value) -> Value {
    let mut s = dps.clone();
    s["properties"]["cliente"] = texto(DESCRICAO_DO_CLIENTE);
    let mut servico = s["properties"]["servico"].clone();
    servico["type"] = json!(["string", "object"]);
    servico["description"] = json!("Servico: ou o servico cadastrado, em texto (o codigo, o melhor, ou parte da descricao; por exemplo \"consulta\"), ou o objeto da DPS com os dados do servico. No objeto, o campo codigo escolhe o servico cadastrado e os outros campos que voce informar valem sobre o cadastro, por exemplo {\"codigo\": \"consulta\", \"descricao\": \"Revisao de 10 mil km\"}. O cadastro completa a descricao, o codigo de tributacao, o NBS, a aliquota do ISSQN, o IBS/CBS (ibscbs) e o valor (valores.servico) so' onde o pedido nao traz. Se a referencia casar com mais de um servico ou com nenhum, o pedido e' recusado com a explicacao.");
    servico["properties"]["codigo"] =
        texto("Codigo (ou parte da descricao) do servico cadastrado, por exemplo \"consulta\".");
    s["properties"]["servico"] = servico;
    s
}

/// Schema da DPS (`conferir_dps`, `montar_dps`) com `cliente` e `servico` por referencia: o que o cadastro completa nao
/// precisa vir, entao so' o `servico` e' exigido.
#[must_use]
pub fn dps_por_referencia() -> Value {
    let mut s = propriedades_do_pedido(&super::schemas::dps());
    s["required"] = json!(["servico"]);
    s
}

/// Schema de `emitir_nfse` com `cliente` e `servico` por referencia.
#[must_use]
pub fn dps_de_emissao_por_referencia() -> Value {
    let mut s = propriedades_do_pedido(&super::schemas::dps_de_emissao());
    s["required"] = json!(["servico"]);
    super::schemas::com_idempotencia(s)
}

/// O campo `cliente` do pedido da NF-e e da NFC-e: o destinatario (o consumidor, na NFC-e) vem do cadastro.
#[must_use]
pub fn cliente_da_nfe() -> Value {
    texto("Cliente cadastrado, no lugar do dest (o destinatario; na NFC-e, o consumidor). Informe o apelido (o melhor), o CPF/CNPJ ou parte do nome, por exemplo \"padaria\". O programa NUNCA escolhe: se casar com mais de um cliente, o pedido e' recusado com a lista dos candidatos; se nao casar com nenhum, cadastre o cliente (gravar_cliente) antes. Nao use junto com dest. Cliente do exterior so' na NFS-e.")
}

/// O campo `produto` de um item do pedido da NF-e e da NFC-e: o item vem do cadastro de produtos.
#[must_use]
pub fn produto_do_item() -> Value {
    texto("Produto cadastrado, para este item: o codigo (o melhor) ou parte da descricao, por exemplo \"cafe\". O cadastro completa codigo, descricao, ncm, cfop, unidade, valor_unitario, gtin, cest e os grupos icms, pis e cofins so' onde o item nao traz (o grupo que o item traz e' do item inteiro); a quantidade e os valores de imposto (vbc, v_icms, valor) que o CST pede vao no item. O programa NUNCA escolhe: se casar com mais de um produto, o pedido e' recusado com a lista dos candidatos; se nao casar com nenhum, cadastre o produto (gravar_produto) antes.")
}

/// Schema de `listar_clientes`, `listar_servicos` e `listar_produtos`.
#[must_use]
pub fn lista(o_que: &str) -> Value {
    objeto(
        "Lista os cadastros em ordem de apelido (ou codigo); o CPF/CNPJ do cliente volta mascarado.",
        vec![(
            "busca",
            texto(&format!(
                "So' os {o_que} que casam com o texto (sem acento e sem diferenca de maiusculas): apelido ou codigo, nome ou descricao, documento. Sem busca, todos."
            )),
        )],
    )
}

/// Schema de `mostrar_cliente`, `mostrar_servico` e `mostrar_produto`.
#[must_use]
pub fn mostrar(o_que: &str) -> Value {
    let mut s = objeto(
        "Mostra um cadastro inteiro.",
        vec![(
            "referencia",
            texto(&format!(
                "O apelido (ou codigo) do {o_que}, o CPF/CNPJ (so' no cliente) ou parte do nome (ou da descricao). Se casar com mais de um, volta o erro com a lista dos candidatos."
            )),
        )],
    );
    s["required"] = json!(["referencia"]);
    s
}

/// Schema de `apagar_cliente`.
#[must_use]
pub fn apagar_cliente() -> Value {
    let mut s = objeto(
        "Apaga o cliente de apelido exato (nunca por aproximacao).",
        vec![(
            "apelido",
            texto("O apelido exato do cliente, por exemplo \"padaria\"."),
        )],
    );
    s["required"] = json!(["apelido"]);
    s
}

/// Schema de `apagar_servico`.
#[must_use]
pub fn apagar_servico() -> Value {
    let mut s = objeto(
        "Apaga o servico de codigo exato (nunca por aproximacao).",
        vec![(
            "codigo",
            texto("O codigo exato do servico, por exemplo \"consulta\"."),
        )],
    );
    s["required"] = json!(["codigo"]);
    s
}

/// Schema de `apagar_produto`.
#[must_use]
pub fn apagar_produto() -> Value {
    let mut s = objeto(
        "Apaga o produto de codigo exato (nunca por aproximacao).",
        vec![(
            "codigo",
            texto("O codigo exato do produto, por exemplo \"cafe\"."),
        )],
    );
    s["required"] = json!(["codigo"]);
    s
}

/// Schema de `gravar_cliente`: os campos do cadastro e o `trocar`.
#[must_use]
pub fn cliente() -> Value {
    let mut s = objeto(
        "Cadastra um cliente (ou, com trocar, troca o cadastro inteiro). Exemplo: {\"apelido\": \"padaria\", \"documento\": \"11222333000181\", \"nome\": \"Padaria Exemplo LTDA\", \"endereco\": {\"cmun\": \"3550308\", \"cep\": \"01001000\", \"logradouro\": \"Rua A\", \"numero\": \"10\", \"bairro\": \"Centro\"}}",
        vec![
            ("apelido", texto("Nome curto para pedir a nota depois, por exemplo \"padaria\". Unico, sem diferenca de maiusculas e acentos. Sem barra.")),
            ("documento", texto("CPF (11 digitos) ou CNPJ (14), com ou sem pontuacao; o digito verificador e' conferido. Cliente do exterior nao tem: use nif ou sem_nif.")),
            ("nome", texto("Nome ou razao social.")),
            ("inscricao_municipal", texto("Inscricao municipal (opcional).")),
            ("inscricao_estadual", texto("Inscricao estadual (2 a 14 digitos) ou ISENTO (opcional; usada na NF-e).")),
            ("indicador_ie", json!({"type": ["integer", "string"], "description": "Indicador da IE do destinatario na NF-e: 1 contribuinte, 2 isento, 9 nao contribuinte. Sem ele, o programa deduz da inscricao_estadual."})),
            ("nif", texto("NIF do cliente do exterior que nao tem CPF nem CNPJ (so' NFS-e).")),
            ("sem_nif", json!({"type": ["integer", "string"], "description": "Motivo de nao ter NIF no exterior: 0 nao informado, 1 dispensado, 2 nao exigencia (so' NFS-e)."})),
            ("endereco", objeto("Endereco do cliente. Para a NFS-e: cmun e cep. Para a NF-e: tambem logradouro, numero, bairro e o nome do municipio; a UF vem do codigo do municipio.", vec![
                ("logradouro", texto("Logradouro.")),
                ("numero", texto("Numero.")),
                ("bairro", texto("Bairro.")),
                ("cmun", texto("Codigo IBGE do municipio, 7 digitos.")),
                ("cep", texto("CEP, 8 digitos.")),
                ("complemento", texto("Complemento.")),
                ("municipio", texto("Nome do municipio (NF-e).")),
                ("uf", texto("UF, duas letras (NF-e); sem ela vale a do codigo do municipio.")),
                ("pais", texto("Pais, codigo ISO (cliente do exterior).")),
                ("cod_postal", texto("Codigo postal (cliente do exterior).")),
                ("cidade", texto("Cidade (cliente do exterior).")),
                ("estado", texto("Estado ou provincia (cliente do exterior).")),
            ])),
            ("email", texto("E-mail (opcional).")),
            ("telefone", texto("Telefone, 6 a 14 digitos (opcional).")),
            ("trocar", json!({"type": "boolean", "description": "true troca o cadastro inteiro de um apelido que ja existe; sem ele, o apelido que ja existe e' recusado."})),
        ],
    );
    s["required"] = json!(["apelido", "nome"]);
    s
}

/// Schema de `gravar_servico`: os campos do cadastro e o `trocar`.
#[must_use]
pub fn servico() -> Value {
    let mut s = objeto(
        "Cadastra um servico (ou, com trocar, troca o cadastro inteiro). Exemplo: {\"codigo\": \"consulta\", \"descricao\": \"Consulta de rotina\", \"ctribnac\": \"040101\", \"valor\": \"150,00\"}",
        vec![
            ("codigo", texto("Nome curto para pedir a nota depois, por exemplo \"consulta\". Unico, sem diferenca de maiusculas e acentos. Sem barra.")),
            ("descricao", texto("Descricao do servico: vai para a descricao do servico da nota.")),
            ("ctribnac", texto("Codigo de tributacao nacional, 6 digitos da Lista Nacional (por exemplo 040101).")),
            ("cnbs", texto("Codigo NBS, 9 digitos (opcional).")),
            ("ctribmun", texto("Codigo de tributacao municipal, se o municipio tem (opcional).")),
            ("aliquota", texto("Aliquota do ISSQN em percentual, ate 5 (opcional; so' vai para a nota onde o regime do emitente a leva).")),
            ("ibscbs", objeto("Grupo IBS/CBS do servico (opcional), com os mesmos nomes do pedido.", vec![
                ("cind_op", texto("Indicador da operacao, 6 digitos.")),
                ("cst", texto("CST do IBS/CBS, 3 digitos.")),
                ("cclass_trib", texto("Classificacao tributaria, 6 digitos.")),
            ])),
            ("valor", texto("Valor padrao do servico, por exemplo 150,00 (opcional): vale quando o pedido nao traz o valor.")),
            ("trocar", json!({"type": "boolean", "description": "true troca o cadastro inteiro de um codigo que ja existe; sem ele, o codigo que ja existe e' recusado."})),
        ],
    );
    s["required"] = json!(["codigo", "descricao", "ctribnac"]);
    s
}

/// Schema de `gravar_produto`: os campos do cadastro e o `trocar`.
#[must_use]
pub fn produto() -> Value {
    let mut s = objeto(
        "Cadastra um produto da NF-e e da NFC-e (ou, com trocar, troca o cadastro inteiro). Exemplo: {\"codigo\": \"cafe\", \"descricao\": \"Cafe torrado 500g\", \"ncm\": \"09012100\", \"cfop\": \"5102\", \"unidade\": \"UN\", \"valor_unitario\": \"15,90\", \"icms\": {\"codigo\": \"102\", \"orig\": 0}, \"pis\": {\"cst\": \"49\"}, \"cofins\": {\"cst\": \"49\"}}",
        vec![
            ("codigo", texto("Codigo do produto (vai para o cProd da nota), por exemplo \"cafe\" ou \"1001\". Unico, sem diferenca de maiusculas e acentos. Sem barra.")),
            ("descricao", texto("Descricao do produto (xProd), ate 120 caracteres.")),
            ("ncm", texto("NCM, 8 digitos (00 para o que nao e' mercadoria).")),
            ("cfop", texto("CFOP padrao, 4 digitos, por exemplo 5102 (opcional; a venda para outra UF pede o CFOP no item).")),
            ("unidade", texto("Unidade comercial, ate 6 caracteres: UN, KG, CX...")),
            ("valor_unitario", texto("Valor unitario padrao, por exemplo 15,90 (opcional): vale quando o item nao traz.")),
            ("gtin", texto("GTIN (codigo de barras), 8, 12, 13 ou 14 digitos; o digito verificador e o prefixo GS1 sao conferidos (opcional; sem ele, SEM GTIN).")),
            ("cest", texto("CEST, 7 digitos (opcional; mercadoria com substituicao tributaria).")),
            ("cbenef", texto("Codigo do beneficio fiscal da UF, 8 ou 10 caracteres (opcional).")),
            ("extipi", texto("EXTIPI, 2 ou 3 digitos (opcional).")),
            ("producao_propria", json!({"type": "boolean", "description": "true: fabricado pelo emitente; false (o padrao): comprado para revender. So' a interface de desktop o usa, para escolher o CFOP pelo destino; no pedido, o CFOP vem do item ou do cfop do cadastro."})),
            ("icms", objeto("ICMS do produto (opcional).", vec![
                ("codigo", texto("CST (2 digitos, regime normal) ou CSOSN (3 digitos, Simples Nacional). Sem ele, o grupo guarda so' a origem, que completa o icms do item que nao a traz.")),
                ("orig", json!({"type": ["integer", "string"], "description": "Origem da mercadoria, 0 a 8 (sem ela, 0)."})),
                ("p_icms", texto("Aliquota do ICMS em percentual (opcional).")),
            ])),
            ("pis", objeto("PIS do produto (opcional).", vec![
                ("cst", texto("CST do PIS, 2 digitos.")),
                ("aliquota", texto("Aliquota em percentual (opcional).")),
            ])),
            ("cofins", objeto("COFINS do produto (opcional).", vec![
                ("cst", texto("CST da COFINS, 2 digitos.")),
                ("aliquota", texto("Aliquota em percentual (opcional).")),
            ])),
            ("ibscbs", objeto("Classificacao do IBS/CBS do produto (opcional): completa o grupo ibscbs que o item traz sem cst e cclass_trib (o vbc e' do item).", vec![
                ("cst", texto("CST do IBS/CBS, 3 digitos.")),
                ("cclass_trib", texto("Classificacao tributaria, 6 digitos (comeca pelo CST).")),
            ])),
            ("seletivo", objeto("Imposto Seletivo do produto (opcional): completa o grupo seletivo que o item traz sem cst e cclass_trib_is (a base e' do item).", vec![
                ("cclass_trib_is", texto("Classificacao do Imposto Seletivo, 6 digitos: 410003 para quem revende o produto ja' tributado, 000001 na primeira venda de quem fabrica ou importa.")),
                ("p_alcool", texto("Teor alcoolico em percentual, ate 1 casa (bebidas; opcional).")),
                ("p_is", texto("Aliquota em percentual, so' onde a tabela oficial nao a traz (veiculos; opcional).")),
                ("litros_alcool", texto("Litros de alcool do ano anterior (pequeno produtor; opcional).")),
                ("cclass_trib_is_reg", texto("Classificacao que valeria sem a suspensao, 6 digitos (classificacoes 550; opcional).")),
            ])),
            ("trocar", json!({"type": "boolean", "description": "true troca o cadastro inteiro de um codigo que ja existe; sem ele, o codigo que ja existe e' recusado."})),
        ],
    );
    s["required"] = json!(["codigo", "descricao", "ncm", "unidade"]);
    s
}

/// Schema de `importar_clientes`, `importar_servicos` e `importar_produtos`.
#[must_use]
pub fn importacao(o_que: &str) -> Value {
    let mut s = objeto(
        "Importa uma lista, TUDO OU NADA: se uma linha for recusada, nada e' gravado e o erro diz cada linha e o motivo.",
        vec![
            ("dados", texto(&format!("O conteudo do arquivo: CSV (primeira linha com os nomes dos campos, separador ; ou ,; campos de grupo com ponto, como endereco.cmun ou icms.codigo) ou uma lista JSON de {o_que}."))),
            ("formato", json!({"type": "string", "enum": ["csv", "json"], "description": "csv ou json; sem ele, o programa ve pelo comeco do texto."})),
            ("substituir", json!({"type": "boolean", "description": "true troca quem ja existe (no JSON, o cadastro inteiro; no CSV, so' as colunas que a planilha tem); sem ele, o que ja existe recusa a importacao."})),
        ],
    );
    s["required"] = json!(["dados"]);
    s
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn o_pedido_por_referencia_exige_so_o_servico() {
        let s = dps_por_referencia();
        assert_eq!(s["required"], json!(["servico"]));
        assert!(s["properties"]["cliente"].is_object());
        assert_eq!(
            s["properties"]["servico"]["type"],
            json!(["string", "object"])
        );
        assert!(s["properties"]["servico"]["properties"]["codigo"].is_object());
        // o que a DPS ja tinha continua la
        assert!(s["properties"]["tomador"].is_object());
        assert!(s["properties"]["servico"]["properties"]["ctribnac"].is_object());
        let e = dps_de_emissao_por_referencia();
        assert_eq!(e["required"], json!(["servico"]));
        assert_eq!(e["properties"]["cliente"], s["properties"]["cliente"]);
    }

    #[test]
    fn todo_schema_e_objeto_com_tipo() {
        for s in [
            lista("clientes"),
            mostrar("cliente"),
            apagar_cliente(),
            apagar_servico(),
            apagar_produto(),
            cliente(),
            servico(),
            produto(),
            importacao("clientes"),
            dps_por_referencia(),
        ] {
            assert_eq!(s["type"], json!("object"));
        }
    }
}
