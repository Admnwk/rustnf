// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Mascaras e filtros de digitacao: o texto que a tela mostra e o valor limpo que vai para a configuracao.

use rustnf::danfse::municipio;

/// A frase com maiuscula na primeira letra: as mensagens da biblioteca comecam em minuscula, e a tela nao.
#[must_use]
pub fn frase(texto: &str) -> String {
    let mut letras = texto.trim().chars();
    match letras.next() {
        Some(primeira) => primeira.to_uppercase().chain(letras).collect(),
        None => String::new(),
    }
}

/// O que se diz do pedido que ficou sem resposta quando outra tentativa ou a conferencia nao decide.
pub const PEDIDO_EM_ABERTO: &str =
    "O pedido anterior continua sem resposta e pode ter sido registrado.";

/// A frase da tentativa (ou da conferencia) que nem saiu, com um pedido anterior sem resposta: o motivo vale so' para a de agora.
#[must_use]
pub fn tentativa_que_nao_saiu(motivo: &str) -> String {
    format!(
        "Esta tentativa não saiu: {}. {PEDIDO_EM_ABERTO}",
        motivo.trim().trim_end_matches('.')
    )
}

/// So' os digitos de `texto`, no maximo `limite`.
#[must_use]
pub fn so_digitos(texto: &str, limite: usize) -> String {
    texto
        .chars()
        .filter(char::is_ascii_digit)
        .take(limite)
        .collect()
}

/// Letras e digitos de `texto`, em maiusculas (o CNPJ pode ter letras), no maximo 14.
#[must_use]
pub fn limpar_documento(texto: &str) -> String {
    texto
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_uppercase())
        .take(14)
        .collect()
}

fn com_separadores(limpo: &str, antes_de: &[(usize, char)]) -> String {
    let mut saida = String::with_capacity(limpo.len() + 4);
    for (i, c) in limpo.chars().enumerate() {
        if let Some((_, sep)) = antes_de.iter().find(|(pos, _)| *pos == i) {
            saida.push(*sep);
        }
        saida.push(c);
    }
    saida
}

/// O documento com mascara: ate 11 digitos aparecem como CPF (`999.999.999-99`); a partir do 12o caractere, ou com
/// letra, como CNPJ (`99.999.999/9999-99`).
#[must_use]
pub fn formatar_documento(texto: &str) -> String {
    let limpo = limpar_documento(texto);
    if limpo.len() <= 11 && limpo.bytes().all(|b| b.is_ascii_digit()) {
        com_separadores(&limpo, &[(3, '.'), (6, '.'), (9, '-')])
    } else {
        com_separadores(&limpo, &[(2, '.'), (5, '.'), (8, '/'), (12, '-')])
    }
}

/// O documento de um resumo: CPF mascarado (`***.***.***-NN`) e CNPJ inteiro e formatado. Documento de outro
/// tamanho vira `***`.
#[must_use]
pub fn documento_para_resumo(texto: &str) -> String {
    let limpo = limpar_documento(texto);
    match limpo.len() {
        11 => format!("***.***.***-{}", &limpo[9..]),
        14 => formatar_documento(&limpo),
        _ => "***".into(),
    }
}

/// Mantem so' o que cabe num percentual digitado: digitos e um unico separador decimal (`,` ou `.`).
#[must_use]
pub fn filtrar_decimal(texto: &str) -> String {
    let mut saida = String::new();
    let mut viu_separador = false;
    for c in texto.chars() {
        if c.is_ascii_digit() {
            saida.push(c);
        } else if (c == ',' || c == '.') && !viu_separador {
            viu_separador = true;
            saida.push(c);
        }
        if saida.len() >= 9 {
            break;
        }
    }
    saida
}

/// Mantem os digitos, os pontos e as virgulas como a pessoa digitou (`1.5`, `120.000,00`), ate' 18 letras. Quem le o numero
/// e' [`dinheiro_para_decimal`], com o texto completo: a mascara do dinheiro apaga o ponto recem-digitado, e `1.5` virava 15.
#[must_use]
pub fn filtrar_com_milhar(texto: &str) -> String {
    texto
        .chars()
        .filter(|c| c.is_ascii_digit() || matches!(c, ',' | '.'))
        .take(18)
        .collect()
}

/// A quantidade ou os litros digitados (`1.200,50`, `1.5`, `0`) como decimal com ponto. `None` para o vazio e para tudo que
/// nao esta' bem escrito, em vez de outro numero: a virgula e' decimal, uma so', com ate' 2 casas; o ponto e' decimal com 1
/// ou 2 digitos depois e milhar em grupos de 3, sem zero na frente (`0.500`: 0,5 ou 500?).
#[must_use]
pub fn quantidade_com_milhar(texto: &str) -> Option<String> {
    let so_numero = |t: &str| t.chars().all(|c| c.is_ascii_digit());
    let t = texto.trim();
    let grupos: Vec<&str> = t.split('.').collect();
    let (inteira, decimais) = match (t.split_once(','), grupos.as_slice()) {
        (Some(partes), _) => partes,
        (None, [i, d]) if (1..=2).contains(&d.len()) => (*i, *d),
        (None, _) => (t, ""),
    };
    let grupos: Vec<&str> = inteira.split('.').collect();
    let milhar = grupos.len() > 1;
    let bem_escrito = !milhar
        || ((1..=3).contains(&grupos[0].len())
            && !grupos[0].starts_with('0')
            && grupos[1..].iter().all(|g| g.len() == 3));
    let digitos = grupos.concat();
    let decimais = decimais.trim_end_matches('0');
    if !bem_escrito
        || !so_numero(&digitos)
        || !so_numero(decimais)
        || decimais.len() > 2
        || digitos.len() > 13
        || !t.chars().any(|c| c.is_ascii_digit())
    {
        return None;
    }
    let inteira = Some(digitos.trim_start_matches('0')).filter(|i| !i.is_empty());
    let inteira = inteira.unwrap_or("0");
    Some(if decimais.is_empty() {
        inteira.to_string()
    } else {
        format!("{inteira}.{decimais}")
    })
}

/// O dinheiro ENQUANTO se digita: fica como a pessoa escreveu (`12.50`, `1.234`), so' sem o que nao e' numero. A mascara que
/// reagrupava a cada tecla apagava o ponto recem-digitado (`12.50` virava 1.250) e lia o milhar cortado pelo Backspace como
/// centavos (`1.23`). O sinal fica, para a conversao o recusar a' vista de quem digitou. Quem formata e' [`arrumar_dinheiro`],
/// ao sair do campo.
#[must_use]
pub fn filtrar_dinheiro(texto: &str) -> String {
    texto
        .chars()
        .filter(|c| c.is_ascii_digit() || matches!(c, ',' | '.' | '-'))
        .take(24)
        .collect()
}

/// O dinheiro digitado como a tela o mostra fora da digitacao (`12.50` -> `12,50`; `1500` -> `1.500,00`). O que nao e' um valor
/// certo fica como esta', para a pessoa ver e corrigir.
#[must_use]
pub fn arrumar_dinheiro(texto: &str) -> String {
    dinheiro_para_centavos(texto).map_or_else(|| texto.to_string(), centavos_para_dinheiro)
}

/// O dinheiro arrumado sem os pontos do milhar, para editar (`1.500,00` -> `1500,00`): com eles no campo, apagar um digito de
/// `1.234` deixava `1.23`. Texto que nao esta' arrumado fica como esta'.
#[must_use]
pub fn dinheiro_para_editar(texto: &str) -> String {
    let arrumado = arrumar_dinheiro(texto) == texto || formatar_dinheiro(texto) == texto;
    if !texto.is_empty() && dinheiro_para_centavos(texto).is_some() && arrumado {
        texto.replace('.', "")
    } else {
        texto.to_string()
    }
}

/// Onde o cursor fica (em bytes) quando a mascara troca `antes` por `depois`: depois das mesmas letras e digitos. Sem isto ele
/// ia para o fim, e o segundo digito de uma correcao no meio do numero entrava no lugar errado.
#[must_use]
pub fn cursor_depois_da_mascara(antes: &str, cursor: usize, depois: &str) -> usize {
    let Some(inicio) = antes.get(..cursor).filter(|_| cursor < antes.len()) else {
        return depois.len();
    };
    if depois.starts_with(inicio) {
        return inicio.len();
    }
    let separa = |c: char| !c.is_alphanumeric() && c != ',';
    let iguais = |a: char, b: char| a.to_lowercase().eq(b.to_lowercase());
    let mut pos = 0;
    for c in inicio.chars().filter(|c| !separa(*c)) {
        let achado = depois[pos..].char_indices().find(|(_, d)| !separa(*d));
        // o que a mascara tirou (letra num campo de digitos) nao anda o cursor
        if let Some((i, d)) = achado.filter(|(_, d)| iguais(c, *d)) {
            pos += i + d.len_utf8();
        }
    }
    pos
}

/// Separa o texto de um valor em dinheiro em (parte inteira sem zeros a esquerda, digitos depois do separador decimal),
/// sem cortar nada. O separador decimal e' a virgula; com virgula E ponto, o que vem por ultimo (`1,234.56`, colado de um
/// programa em ingles, e' 1234,56: antes virava 1,23). So' com ponto, ele e' decimal quando seguido de 1 ou 2 digitos
/// (`12.5`); depois de 3 digitos e' milhar (`1.234`).
fn partes_brutas(texto: &str) -> (String, Option<String>) {
    let limpo: String = texto
        .chars()
        .filter(|c| c.is_ascii_digit() || *c == ',' || *c == '.')
        .collect();
    let virgula = limpo.rfind(',');
    let ponto = limpo.rfind('.');
    let decimal = match (virgula, ponto) {
        (Some(v), Some(p)) => Some(v.max(p)),
        (Some(v), None) => Some(v),
        // `.50` e' 0,50 (antes o ponto no inicio virava milhar e o valor saia 50)
        (None, Some(p)) => (1..=2).contains(&(limpo.len() - p - 1)).then_some(p),
        (None, None) => None,
    };
    let (inteira, centavos) = match decimal {
        Some(d) => (&limpo[..d], Some(&limpo[d + 1..])),
        None => (limpo.as_str(), None),
    };
    let inteira: String = inteira.chars().filter(char::is_ascii_digit).collect();
    let centavos = centavos.map(|c| c.chars().filter(char::is_ascii_digit).collect::<String>());
    (inteira.trim_start_matches('0').to_string(), centavos)
}

/// As partes para a mascara de digitacao: ate' 13 digitos inteiros e 2 de centavos (o resto nao aparece no campo).
fn partes_do_dinheiro(texto: &str) -> (String, Option<String>) {
    let (inteira, centavos) = partes_brutas(texto);
    (
        inteira.chars().take(13).collect(),
        centavos.map(|c| c.chars().take(2).collect()),
    )
}

/// O dinheiro como a tela o mostra enquanto se digita: milhar com ponto e centavos com virgula (`1.234,56`). Ate 13
/// digitos na parte inteira e 2 nos centavos.
#[must_use]
pub fn formatar_dinheiro(texto: &str) -> String {
    let (inteira, centavos) = partes_do_dinheiro(texto);
    if inteira.is_empty() && centavos.is_none() {
        return String::new();
    }
    let inteira = if inteira.is_empty() {
        "0".to_string()
    } else {
        inteira
    };
    let mut agrupada = String::new();
    for (i, c) in inteira.chars().enumerate() {
        if i > 0 && (inteira.len() - i) % 3 == 0 {
            agrupada.push('.');
        }
        agrupada.push(c);
    }
    match centavos {
        Some(c) => format!("{agrupada},{c}"),
        None => agrupada,
    }
}

/// So' com ponto, sem ser decimal (1 ou 2 digitos no fim) nem milhar bem formado (1 a 3 digitos, depois grupos de 3):
/// `12.3456`, `10.5000`, `1234.567`; ou com virgula e o milhar mal formado antes dela (`1,2,3`). A mascara de digitacao reagrupa isso (`123.456`, quem digita ve), mas na conversao
/// o texto e' ambiguo: antes virava 10.000 vezes o valor.
fn milhar_irregular(texto: &str) -> bool {
    let limpo: String = texto
        .chars()
        .filter(|c| c.is_ascii_digit() || *c == ',' || *c == '.')
        .collect();
    let grupos: Vec<&str> = limpo.split([',', '.']).collect();
    if grupos.len() == 1 {
        return false;
    }
    // com virgula, o ultimo separador e' sempre o decimal
    let ultimo_decimal =
        limpo.contains(',') || grupos.last().is_some_and(|g| (1..=2).contains(&g.len()));
    // um ponto so' e o fim com 1 ou 2 digitos: decimal (`12.5`, `.50`, `1234.56`)
    if ultimo_decimal && grupos.len() == 2 {
        return false;
    }
    // com mais pontos, o que vem antes do decimal tem de ser milhar bem formado (`1.234.56` sim; `10.50.00` nao)
    let inteiros = if ultimo_decimal {
        &grupos[..grupos.len() - 1]
    } else {
        &grupos[..]
    };
    !((1..=3).contains(&inteiros[0].len()) && inteiros[1..].iter().all(|g| g.len() == 3))
}

/// O dinheiro digitado (`1.234,56`) como decimal com ponto (`1234.56`), no formato do pedido. Vazio, sem digito
/// nenhum ou ambiguo (`12.3456`): `None`.
#[must_use]
pub fn dinheiro_para_decimal(texto: &str) -> Option<String> {
    // o valor que perderia algo na conversao e' invalido, nunca cortado calado: o sinal (dinheiro da nota nao e'
    // negativo), o 14o digito inteiro e a 3a casa decimal que nao e' zero
    if texto.contains('-') || milhar_irregular(texto) {
        return None;
    }
    let (inteira, centavos) = partes_brutas(texto);
    if inteira.len() > 13
        || centavos
            .as_deref()
            .is_some_and(|c| c.chars().skip(2).any(|d| d != '0'))
    {
        return None;
    }
    let centavos = centavos.map(|c| c.chars().take(2).collect::<String>());
    let centavos = centavos.filter(|c| !c.is_empty());
    // o `0` digitado e' zero, como o `0,00`; sem digito nenhum nao ha' valor
    if inteira.is_empty() && centavos.is_none() && !texto.contains('0') {
        return None;
    }
    let inteira = if inteira.is_empty() {
        "0".to_string()
    } else {
        inteira
    };
    Some(match centavos {
        Some(c) => format!("{inteira}.{c:0<2}"),
        None => inteira,
    })
}

/// O dinheiro digitado (`1.234,56`) em centavos inteiros (`123456`). Vazio ou invalido: `None`.
#[must_use]
pub fn dinheiro_para_centavos(texto: &str) -> Option<i64> {
    let decimal = dinheiro_para_decimal(texto)?;
    let (inteira, centavos) = decimal.split_once('.').unwrap_or((&decimal, "00"));
    let inteira: i64 = inteira.parse().ok()?;
    let centavos: i64 = centavos.parse().ok()?;
    inteira.checked_mul(100)?.checked_add(centavos)
}

/// Centavos inteiros como a tela mostra o dinheiro, sempre com 2 casas (`-1.234,50`).
#[must_use]
pub fn centavos_para_dinheiro(centavos: i64) -> String {
    let sinal = if centavos < 0 { "-" } else { "" };
    let abs = centavos.unsigned_abs();
    let inteira = formatar_dinheiro(&(abs / 100).to_string());
    let inteira = if inteira.is_empty() {
        "0".into()
    } else {
        inteira
    };
    format!("{sinal}{inteira},{:02}", abs % 100)
}

/// Um decimal com ponto (`1234.56`) como a tela o mostra (`1.234,56`).
#[must_use]
pub fn decimal_para_dinheiro(decimal: &str) -> String {
    formatar_dinheiro(&decimal.replace('.', ","))
}

/// O CEP com mascara (`01310-100`), no maximo 8 digitos.
#[must_use]
pub fn formatar_cep(texto: &str) -> String {
    com_separadores(&so_digitos(texto, 8), &[(5, '-')])
}

/// A data digitada como `DD/MM/AAAA`: so' digitos, barras sozinhas.
#[must_use]
pub fn formatar_data_br(texto: &str) -> String {
    com_separadores(&so_digitos(texto, 8), &[(2, '/'), (4, '/')])
}

/// `DD/MM/AAAA` -> `AAAA-MM-DD`, se for uma data que existe (ano de 2000 a 2099, como a DPS aceita).
#[must_use]
pub fn data_br_para_iso(texto: &str) -> Option<String> {
    let texto = texto.trim();
    if texto.len() != 10 {
        return None;
    }
    let data = chrono::NaiveDate::parse_from_str(texto, "%d/%m/%Y").ok()?;
    if !(2000..=2099).contains(&chrono::Datelike::year(&data)) {
        return None;
    }
    Some(data.format("%Y-%m-%d").to_string())
}

/// `AAAA-MM-DD` -> `DD/MM/AAAA`; texto que nao e' uma data volta como veio.
#[must_use]
pub fn iso_para_data_br(texto: &str) -> String {
    chrono::NaiveDate::parse_from_str(texto.trim(), "%Y-%m-%d")
        .map_or_else(|_| texto.to_string(), |d| d.format("%d/%m/%Y").to_string())
}

/// O telefone com mascara: `(11) 98888-7777` (11 digitos) ou `(11) 8888-7777` (10); menos que isso aparece por
/// partes. Com mais de 11 (o codigo do pais, ou digitos a mais) vai inteiro, com `+` na frente: cortado, seria outro numero.
#[must_use]
pub fn formatar_telefone(texto: &str) -> String {
    let d = so_digitos(texto, 40);
    match d.len() {
        12.. => format!("+{d}"),
        0 => String::new(),
        1..=2 => format!("({d}"),
        3..=6 => format!("({}) {}", &d[..2], &d[2..]),
        7..=10 => format!("({}) {}-{}", &d[..2], &d[2..d.len() - 4], &d[d.len() - 4..]),
        _ => format!("({}) {}-{}", &d[..2], &d[2..7], &d[7..]),
    }
}

/// O NBS com mascara (`1.2603.00.00`), no maximo 9 digitos.
#[must_use]
pub fn formatar_nbs(texto: &str) -> String {
    com_separadores(&so_digitos(texto, 9), &[(1, '.'), (5, '.'), (7, '.')])
}

/// O codigo de tributacao nacional com mascara (`14.01.01`), no maximo 6 digitos.
#[must_use]
pub fn formatar_ctribnac(texto: &str) -> String {
    com_separadores(&so_digitos(texto, 6), &[(2, '.'), (4, '.')])
}

/// O que a tela diz ao lado do codigo IBGE do municipio.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RotuloMunicipio {
    /// Nada digitado.
    Vazio,
    /// Menos de 7 digitos.
    Incompleto,
    /// Consta da tabela: nome e UF.
    Encontrado {
        /// Nome em formato de titulo.
        nome: String,
        /// Sigla da UF.
        uf: String,
    },
    /// 7 digitos que nao constam da tabela.
    NaoConsta,
}

impl RotuloMunicipio {
    /// Texto curto para a tela, ou `None` quando nao ha nada a dizer.
    #[must_use]
    pub fn texto(&self) -> Option<String> {
        match self {
            Self::Vazio => None,
            Self::Incompleto => Some("Digite os 7 dígitos do código IBGE.".into()),
            Self::Encontrado { nome, uf } => Some(format!("{nome} - {uf}")),
            Self::NaoConsta => Some("Código não encontrado na tabela de municípios.".into()),
        }
    }
}

/// Procura o municipio pela tabela da biblioteca.
#[must_use]
pub fn rotulo_do_municipio(ibge: &str) -> RotuloMunicipio {
    if ibge.is_empty() {
        return RotuloMunicipio::Vazio;
    }
    if ibge.len() < 7 {
        return RotuloMunicipio::Incompleto;
    }
    match municipio::buscar(ibge) {
        Some((nome, uf)) => RotuloMunicipio::Encontrado {
            nome: municipio::nome_proprio(&nome),
            uf,
        },
        None => RotuloMunicipio::NaoConsta,
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    /// Cada caso que a mascara da quantidade ja' leu errado, ou poderia ler.
    #[test]
    fn a_quantidade_com_milhar_le_certo_ou_nao_le() {
        for (digitado, vale) in [
            ("0", "0"),
            ("0,", "0"),
            ("0,00", "0"),
            ("0.5", "0.5"),
            ("0,50", "0.5"),
            (",5", "0.5"),
            ("1.5", "1.5"),
            ("1.50", "1.5"),
            ("1,500", "1.5"),
            ("1,", "1"),
            ("1.000", "1000"),
            ("120000", "120000"),
            ("120.000", "120000"),
            ("120.000,00", "120000"),
            ("1.234.567", "1234567"),
            ("1.200,50", "1200.5"),
        ] {
            assert_eq!(
                quantidade_com_milhar(digitado).as_deref(),
                Some(vale),
                "{digitado}"
            );
        }
        for nao in [
            "",
            " ",
            ",",
            "1.",
            "0.500",
            "0.500,00",
            "012.345",
            "1234.567",
            "1.2345",
            "1,234",
            "-1",
            "1a",
            "12.34,5",
            "1234,5,6",
            "1,234.56",
            "1.200.5",
            "12345678901234",
        ] {
            assert_eq!(quantidade_com_milhar(nao), None, "{nao}");
        }
    }

    #[test]
    fn frase_ganha_maiuscula_na_primeira_letra() {
        assert_eq!(frase("a competencia nao pode"), "A competencia nao pode");
        assert_eq!(frase("  órgão sem resposta "), "Órgão sem resposta");
        assert_eq!(frase("Já certa."), "Já certa.");
        assert_eq!(frase(""), "");
    }

    #[test]
    fn cpf_e_cnpj_ganham_mascara_conforme_o_tamanho() {
        assert_eq!(formatar_documento(""), "");
        assert_eq!(formatar_documento("5299"), "529.9");
        assert_eq!(formatar_documento("52998224725"), "529.982.247-25");
        assert_eq!(formatar_documento("529.982.247-25"), "529.982.247-25");
        assert_eq!(formatar_documento("112223330001"), "11.222.333/0001");
        assert_eq!(formatar_documento("11222333000181"), "11.222.333/0001-81");
        assert_eq!(
            formatar_documento("11.222.333/0001-81 sobra"),
            "11.222.333/0001-81"
        );
        // CNPJ alfanumerico: letras entram em maiuscula
        assert_eq!(formatar_documento("12abc345000195"), "12.ABC.345/0001-95");
    }

    #[test]
    fn documento_de_resumo_mascara_o_cpf_e_mostra_o_cnpj() {
        assert_eq!(documento_para_resumo("52998224725"), "***.***.***-25");
        assert_eq!(documento_para_resumo("529.982.247-25"), "***.***.***-25");
        assert_eq!(
            documento_para_resumo("11222333000181"),
            "11.222.333/0001-81"
        );
        assert_eq!(documento_para_resumo("123"), "***");
        assert!(!documento_para_resumo("52998224725").contains("529"));
    }

    #[test]
    fn filtros_de_digitacao() {
        assert_eq!(so_digitos("35-503.08x", 7), "3550308");
        assert_eq!(so_digitos("123456789", 7), "1234567");
        assert_eq!(filtrar_decimal("8,8"), "8,8");
        assert_eq!(filtrar_decimal("8.8.8"), "8.88");
        assert_eq!(filtrar_decimal("abc1,2,3"), "1,23");
        assert_eq!(filtrar_decimal("1234567890123"), "123456789");
    }

    #[test]
    fn municipio_mostra_nome_e_uf_ou_o_que_falta() {
        assert_eq!(rotulo_do_municipio(""), RotuloMunicipio::Vazio);
        assert_eq!(rotulo_do_municipio("3550"), RotuloMunicipio::Incompleto);
        assert_eq!(
            rotulo_do_municipio("4106902"),
            RotuloMunicipio::Encontrado {
                nome: "Curitiba".into(),
                uf: "PR".into()
            }
        );
        assert_eq!(
            rotulo_do_municipio("3550308").texto().as_deref(),
            Some("São Paulo - SP")
        );
        assert_eq!(rotulo_do_municipio("0000000"), RotuloMunicipio::NaoConsta);
        assert_eq!(RotuloMunicipio::Vazio.texto(), None);
    }

    /// Tecla a tecla, com o ponto no lugar da virgula e com Backspace.
    #[test]
    fn dinheiro_digitado_tecla_a_tecla_vale_o_que_a_pessoa_escreveu() {
        let teclar = |teclas: &str| {
            let mut campo = String::new();
            for t in teclas.chars() {
                if t == '<' {
                    campo.pop();
                } else {
                    campo.push(t);
                }
                campo = filtrar_dinheiro(&campo);
            }
            arrumar_dinheiro(&campo)
        };
        for (teclas, vale) in [
            ("12.50", "12,50"),
            ("12,5", "12,50"),
            ("1.50", "1,50"),
            ("1234", "1.234,00"),
            ("1234<", "123,00"),
            ("1.500", "1.500,00"),
            ("1.234,56", "1.234,56"),
            ("0", "0,00"),
            ("0,50", "0,50"),
            ("R$ 15", "15,00"),
            ("", ""),
        ] {
            assert_eq!(teclar(teclas), vale, "{teclas}");
        }
        // o que nao e' um valor certo fica a' vista, e nao vira outro
        for t in [
            "-50",
            "10.5000",
            "5,899",
            "12345678901234",
            "1,2,3",
            "12.34,56",
            ".",
        ] {
            assert_eq!(teclar(t), t);
            assert_eq!(dinheiro_para_centavos(t), None, "{t}");
        }
        assert_eq!(dinheiro_para_editar("1.500,00"), "1500,00");
        // o valor sem centavos do cadastro: com o ponto no campo, o Backspace deixava `1.50`
        assert_eq!(dinheiro_para_editar("1.500"), "1500");
        assert_eq!(dinheiro_para_editar("12.50"), "12.50");
        assert_eq!(dinheiro_para_editar(""), "");
    }

    /// `|` marca o cursor.
    #[test]
    fn a_mascara_nao_manda_o_cursor_para_o_fim() {
        for (antes, depois) in [
            ("529.9982.247-25|", "529.998.224-72|"),
            ("529.99|82.247-2", "529.99|8.224-72"),
            ("1|2ABC345", "1|2.ABC.345"),
            ("12a|34", "12|34"),
            ("p|\u{e7}", "P|\u{c7}"),
            ("1.23|4,00", "123|4,00"),
            ("|1.234,00", "|1234,00"),
            ("1.234,|00", "1234,|00"),
            ("rua das |flores", "rua das |flo"),
        ] {
            let cursor = antes.find('|').unwrap();
            let c =
                cursor_depois_da_mascara(&antes.replace('|', ""), cursor, &depois.replace('|', ""));
            assert_eq!(Some(c), depois.find('|'), "{antes}");
        }
    }

    #[test]
    fn dinheiro_ganha_milhar_e_virgula_enquanto_se_digita() {
        assert_eq!(formatar_dinheiro(""), "");
        assert_eq!(formatar_dinheiro("0"), "");
        assert_eq!(formatar_dinheiro("7"), "7");
        assert_eq!(formatar_dinheiro("1234"), "1.234");
        assert_eq!(formatar_dinheiro("1234567"), "1.234.567");
        assert_eq!(formatar_dinheiro("1234,5"), "1.234,5");
        assert_eq!(formatar_dinheiro("1234,567"), "1.234,56");
        assert_eq!(formatar_dinheiro(","), "0,");
        assert_eq!(formatar_dinheiro(",5"), "0,5");
        assert_eq!(formatar_dinheiro("00012"), "12");
        assert_eq!(formatar_dinheiro("R$ 1.234,56abc"), "1.234,56");
        // o que a mascara devolve a si mesma nao muda
        for t in ["1.234", "1.234,56", "0,5", "12", "999.999.999,99"] {
            assert_eq!(formatar_dinheiro(t), t);
        }
    }

    #[test]
    fn ponto_com_um_ou_dois_digitos_no_fim_e_decimal_e_com_tres_e_milhar() {
        assert_eq!(formatar_dinheiro("12.5"), "12,5");
        assert_eq!(formatar_dinheiro("1234.56"), "1.234,56");
        assert_eq!(formatar_dinheiro("1.234"), "1.234");
        assert_eq!(formatar_dinheiro("1.234.567"), "1.234.567");
    }

    #[test]
    fn dinheiro_vira_decimal_com_ponto_e_volta() {
        assert_eq!(
            dinheiro_para_decimal("1.234,56").as_deref(),
            Some("1234.56")
        );
        assert_eq!(dinheiro_para_decimal("150").as_deref(), Some("150"));
        assert_eq!(dinheiro_para_decimal("150,5").as_deref(), Some("150.50"));
        assert_eq!(dinheiro_para_decimal("0,5").as_deref(), Some("0.50"));
        assert_eq!(dinheiro_para_decimal("150,").as_deref(), Some("150"));
        assert_eq!(dinheiro_para_decimal(""), None);
        assert_eq!(dinheiro_para_decimal("abc"), None);
        assert_eq!(dinheiro_para_decimal(","), None);
        assert_eq!(decimal_para_dinheiro("1234.56"), "1.234,56");
        assert_eq!(decimal_para_dinheiro("150"), "150");
        assert_eq!(decimal_para_dinheiro("0.50"), "0,50");
    }

    /// P2 3.3 (varredura de 15/12): o valor colado de um programa em ingles se le certo, e o que perderia algo na
    /// conversao (sinal, 14o digito, 3a casa que nao e' zero) e' invalido, nunca cortado calado.
    #[test]
    fn dinheiro_nao_perde_nada_calado() {
        assert_eq!(
            dinheiro_para_decimal("1,234.56").as_deref(),
            Some("1234.56")
        );
        assert_eq!(
            dinheiro_para_decimal("1.234.567").as_deref(),
            Some("1234567")
        );
        assert_eq!(dinheiro_para_decimal("10,500").as_deref(), Some("10.50"));
        assert_eq!(dinheiro_para_decimal("-50"), None);
        assert_eq!(dinheiro_para_decimal("12.345,678"), None);
        assert_eq!(dinheiro_para_decimal("12345678901234"), None);
        assert_eq!(
            dinheiro_para_decimal("1234567890123").as_deref(),
            Some("1234567890123")
        );
        assert_eq!(dinheiro_para_centavos("1,234.56"), Some(123_456));
    }

    /// Revisao cega 16/12: o ponto no inicio e o ponto com 4+ digitos depois viravam milhar (`.50` saia 50 e `12.3456`
    /// saia 123456).
    #[test]
    fn ponto_ambiguo_nao_multiplica_o_valor() {
        assert_eq!(dinheiro_para_decimal(".50").as_deref(), Some("0.50"));
        assert_eq!(dinheiro_para_decimal(".5").as_deref(), Some("0.50"));
        assert_eq!(formatar_dinheiro(".5"), "0,5");
        for t in [
            "12.3456", "10.5000", "1234.567", "1.23.456", ".", "10.50.00", "1.23.45", "..50",
        ] {
            assert_eq!(dinheiro_para_decimal(t), None, "{t}");
        }
        // o milhar bem formado e o decimal seguem como antes
        assert_eq!(dinheiro_para_decimal("1.234").as_deref(), Some("1234"));
        assert_eq!(
            dinheiro_para_decimal("1.234.56").as_deref(),
            Some("1234.56")
        );
        assert_eq!(
            dinheiro_para_decimal("12.345.678").as_deref(),
            Some("12345678")
        );
        assert_eq!(dinheiro_para_decimal("12.5").as_deref(), Some("12.50"));
        // quem digita depois do milhar ve o valor reagrupado (a mascara nao recusa no meio da digitacao)
        assert_eq!(formatar_dinheiro("12.3456"), "123.456");
    }

    #[test]
    fn centavos_inteiros_ida_e_volta() {
        assert_eq!(dinheiro_para_centavos("1.234,56"), Some(123_456));
        assert_eq!(dinheiro_para_centavos("150"), Some(15_000));
        assert_eq!(dinheiro_para_centavos("0,5"), Some(50));
        assert_eq!(dinheiro_para_centavos(""), None);
        assert_eq!(centavos_para_dinheiro(123_456), "1.234,56");
        assert_eq!(centavos_para_dinheiro(5), "0,05");
        assert_eq!(centavos_para_dinheiro(0), "0,00");
        assert_eq!(centavos_para_dinheiro(-150_050), "-1.500,50");
    }

    #[test]
    fn cep_data_telefone_nbs_e_codigo_de_servico_ganham_mascara() {
        assert_eq!(formatar_cep("01310100"), "01310-100");
        assert_eq!(formatar_cep("0131"), "0131");
        assert_eq!(formatar_cep("01310-100123"), "01310-100");
        assert_eq!(formatar_data_br("21112026"), "21/11/2026");
        assert_eq!(formatar_data_br("2111"), "21/11");
        assert_eq!(formatar_data_br("21/11/2026"), "21/11/2026");
        assert_eq!(formatar_telefone("11988887777"), "(11) 98888-7777");
        assert_eq!(formatar_telefone("1188887777"), "(11) 8888-7777");
        assert_eq!(formatar_telefone("5511988887777"), "+5511988887777");
        assert_eq!(formatar_telefone("+5511988887777"), "+5511988887777");
        // apagado o que sobrou, a mascara volta
        assert_eq!(formatar_telefone("+11988887777"), "(11) 98888-7777");
        assert_eq!(formatar_telefone("119"), "(11) 9");
        assert_eq!(formatar_telefone("1"), "(1");
        assert_eq!(formatar_telefone(""), "");
        assert_eq!(formatar_nbs("126030000"), "1.2603.00.00");
        assert_eq!(formatar_nbs("1.2603"), "1.2603");
        assert_eq!(formatar_ctribnac("140101"), "14.01.01");
        assert_eq!(formatar_ctribnac("1401"), "14.01");
    }

    #[test]
    fn data_br_e_iso_conferem_a_existencia_da_data() {
        assert_eq!(
            data_br_para_iso("21/11/2026").as_deref(),
            Some("2026-11-21")
        );
        assert_eq!(
            data_br_para_iso("29/02/2028").as_deref(),
            Some("2028-02-29")
        );
        assert_eq!(data_br_para_iso("29/02/2027"), None);
        assert_eq!(data_br_para_iso("31/04/2026"), None);
        assert_eq!(data_br_para_iso("21/11"), None);
        assert_eq!(data_br_para_iso("1/1/2026"), None);
        assert_eq!(data_br_para_iso("21/11/1999"), None);
        assert_eq!(iso_para_data_br("2026-11-21"), "21/11/2026");
        assert_eq!(iso_para_data_br("lixo"), "lixo");
    }
}
