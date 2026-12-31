// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

package io.github.admnwk.rustnf

import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.input.OffsetMapping
import androidx.compose.ui.text.input.TransformedText
import androidx.compose.ui.text.input.VisualTransformation

/**
 * Mascaras de digitacao. O campo guarda o valor LIMPO (o que vai ao motor: `52998224725`, `140101`, `1234,5`) e a
 * mascara so' muda o que a tela mostra (`529.982.247-25`, `14.01.01`, `1.234,5`): a mascara apenas insere
 * separadores entre os caracteres do valor limpo, nunca tira nem troca nenhum.
 */
object Mascaras {
    /** Letras e digitos, em maiusculas (o CNPJ novo tem letras), no maximo 14. */
    fun limparDocumento(texto: String): String = texto.filter { it.isAsciiLetraOuDigito() }.uppercase().take(14)

    /** Ate 11 digitos: CPF (`999.999.999-99`); com letra ou a partir do 12o caractere: CNPJ (`99.999.999/9999-99`). */
    fun documento(limpo: String): String =
        if (limpo.length <= 11 && limpo.all { it in '0'..'9' }) {
            comSeparadores(limpo, mapOf(3 to '.', 6 to '.', 9 to '-'))
        } else {
            comSeparadores(limpo, mapOf(2 to '.', 5 to '.', 8 to '/', 12 to '-'))
        }

    /** Codigo da Lista Nacional de Servicos: `140101` -> `14.01.01`. */
    fun codigoServico(limpo: String): String = comSeparadores(limpo, mapOf(2 to '.', 4 to '.'))

    /**
     * O valor ENQUANTO se digita: fica como a pessoa escreveu. Trocar o ponto por virgula na hora perdia a diferenca entre
     * `1.5` e o comeco de `1.500`: o campo mostrava `1,50` e o ultimo zero sumia sem aviso. Quem le o numero e' [limparValor],
     * com o texto inteiro.
     */
    fun digitarValor(texto: String): String = texto.filter { it in '0'..'9' || it == ',' || it == '.' }.take(24)

    /**
     * O texto digitado e' um valor certo: nada se perde em [limparValor] (`12.3456` e `1,2,3` nao servem). O ponto so' e' dos
     * centavos com ate' 2 digitos depois: `1.0000` (um zero a mais no 1.000) saia como 1,00.
     */
    fun valorServe(texto: String): Boolean {
        if (texto.none { it in '0'..'9' }) return false
        val d = separadorDecimal(texto)
        val inteira = if (d < 0) texto else texto.take(d)
        val centavos = if (d < 0) "" else texto.drop(d + 1)
        val grupos = inteira.split('.', ',')
        val milhar = grupos.size == 1 || (grupos[0].length in 1..3 && grupos.drop(1).all { it.length == 3 })
        return milhar && inteira.count { it in '0'..'9' } <= 13 &&
            centavos.all { it in '0'..'9' } && centavos.drop(2).all { it == '0' } &&
            (centavos.length <= 2 || texto[d] == ',')
    }

    /**
     * O valor em reais como o motor o recebe: digitos e uma virgula, ate 2 centavos e 13 digitos inteiros, sem zero a
     * esquerda. O ponto com 1 ou 2 digitos depois e' a virgula (o teclado numerico de muitos aparelhos so' tem o ponto).
     */
    fun limparValor(texto: String): String {
        val decimal = separadorDecimal(texto)
        val inteira = StringBuilder()
        var centavos: StringBuilder? = null
        for ((i, c) in texto.withIndex()) {
            when {
                c in '0'..'9' -> {
                    val cv = centavos
                    if (cv == null) {
                        if (inteira.length < 13) inteira.append(c)
                    } else if (cv.length < 2) {
                        cv.append(c)
                    }
                }
                i == decimal -> centavos = StringBuilder()
            }
        }
        var i = inteira.toString().trimStart('0')
        if (i.isEmpty() && (centavos != null || inteira.isNotEmpty())) i = "0"
        return if (centavos == null) i else "$i,$centavos"
    }

    /**
     * Onde estao os centavos no texto (o indice do separador), ou -1. Com virgula e um ponto depois dela, esse ponto
     * (`1,234.56`). Com virgula, a primeira virgula: os pontos antes
     * dela sao de milhar (`1.234,56`, colado de outro app). So' com pontos: ponto seguido de exatamente 3 digitos em
     * todos os grupos e' milhar (`1.234`, `1.234.567`); senao o ultimo ponto e' o dos centavos (`150.5`, `1234.50`).
     * Antes o primeiro ponto abria os centavos e `1.234,56` virava `1,23`.
     */
    private fun separadorDecimal(t: String): Int {
        val virgula = t.indexOf(',')
        // com virgula E ponto, o separador dos centavos e' o que vem por ultimo: `1,234.56` (colado de um app em ingles)
        // e' 1234,56, nao 1,23
        val ultimoPonto = t.lastIndexOf('.')
        if (virgula >= 0 && ultimoPonto > virgula) return ultimoPonto
        if (virgula >= 0) return virgula
        val pontos = t.indices.filter { t[it] == '.' }
        if (pontos.isEmpty()) return -1
        // o grupo antes do 1o ponto tem de ser de milhar tambem (1 a 3 digitos, sem ser "0"): `0.500` sao centavos
        val primeiro = t.take(pontos.first()).takeLastWhile { it in '0'..'9' }
        val milhar = primeiro.length in 1..3 && primeiro != "0" &&
            pontos.all { p -> t.drop(p + 1).takeWhile { it in '0'..'9' }.length == 3 }
        return if (milhar) -1 else pontos.last()
    }

    /** O valor com o ponto de milhar: `1234567,8` -> `1.234.567,8`. Se a pessoa digitou ponto, fica o texto dela. */
    fun valor(limpo: String): String {
        if ('.' in limpo) return limpo
        val inteira = limpo.substringBefore(',')
        val resto = limpo.substring(inteira.length)
        val agrupada = StringBuilder()
        inteira.forEachIndexed { i, c ->
            if (i > 0 && (inteira.length - i) % 3 == 0) agrupada.append('.')
            agrupada.append(c)
        }
        return agrupada.toString() + resto
    }

    /** O valor para ler, sempre com centavos: `1234,5` -> `1.234,50`; vazio continua vazio. */
    fun valorCompleto(limpo: String): String {
        if (limpo.isEmpty()) return ""
        val inteira = limpo.substringBefore(',').ifEmpty { "0" }
        val centavos = limpo.substringAfter(',', "").padEnd(2, '0')
        return valor("$inteira,$centavos")
    }

    private fun comSeparadores(limpo: String, antesDe: Map<Int, Char>): String = buildString {
        limpo.forEachIndexed { i, c ->
            antesDe[i]?.let { if (i > 0) append(it) }
            append(c)
        }
    }

    /**
     * A ida e a volta do cursor entre o texto limpo e o mostrado, quando `mostrado` e' `limpo` com separadores
     * inseridos: `ida[i]` = posicao no mostrado de quem esta na posicao `i` do limpo; `volta[j]` = quantos
     * caracteres do limpo ha antes da posicao `j` do mostrado.
     */
    fun mapa(limpo: String, mostrado: String): Pair<IntArray, IntArray> {
        val ida = IntArray(limpo.length + 1)
        val volta = IntArray(mostrado.length + 1)
        var i = 0
        for (j in mostrado.indices) {
            volta[j] = i
            if (i < limpo.length && mostrado[j] == limpo[i]) {
                ida[i] = j
                i++
            }
        }
        volta[mostrado.length] = i
        // o cursor depois do ultimo caractere fica no fim do texto mostrado
        ida[limpo.length] = mostrado.length
        return ida to volta
    }

    private fun Char.isAsciiLetraOuDigito() = this in '0'..'9' || this in 'a'..'z' || this in 'A'..'Z'
}

/** A mascara de um campo: mostra `formatar(valor limpo)` com o cursor no lugar certo. */
class Mascara(private val formatar: (String) -> String) : VisualTransformation {
    override fun filter(text: AnnotatedString): TransformedText {
        val limpo = text.text
        val mostrado = formatar(limpo)
        val (ida, volta) = Mascaras.mapa(limpo, mostrado)
        return TransformedText(
            AnnotatedString(mostrado),
            object : OffsetMapping {
                override fun originalToTransformed(offset: Int) = ida[offset.coerceIn(0, limpo.length)]
                override fun transformedToOriginal(offset: Int) = volta[offset.coerceIn(0, mostrado.length)]
            },
        )
    }

    // instancias unicas: a tela compara a mascara por identidade entre uma recomposicao e outra
    companion object {
        val DOCUMENTO = Mascara(Mascaras::documento)
        val CODIGO_SERVICO = Mascara(Mascaras::codigoServico)
        val VALOR = Mascara(Mascaras::valor)
    }
}

/** A nota que vale, do mesmo cliente, com o mesmo valor e do mesmo dia: a segunda igual costuma ser engano. */
internal fun notaIgualA(n: uniffi.rustnf_ffi.NotaEmitida, documento: String, valor: String, dia: String): Boolean =
    n.situacao in listOf("autorizada", "em analise fiscal") && n.tomadorDocumento == documento && n.valor == valor && n.data == dia
