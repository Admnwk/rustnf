// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

package io.github.admnwk.rustnf

import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Test

class MascarasTest {
    @Test
    fun cpfECnpjGanhamMascaraConformeOTamanho() {
        assertEquals("", Mascaras.documento(""))
        assertEquals("529.9", Mascaras.documento("5299"))
        assertEquals("529.982.247-25", Mascaras.documento("52998224725"))
        assertEquals("11.222.333/0001", Mascaras.documento("112223330001"))
        assertEquals("11.222.333/0001-81", Mascaras.documento("11222333000181"))
        // CNPJ alfanumerico: letras em maiuscula, mascara de CNPJ desde o inicio
        assertEquals("12ABC345000195", Mascaras.limparDocumento("12.abc.345/0001-95 sobra"))
        assertEquals("12.ABC.345/0001-95", Mascaras.documento("12ABC345000195"))
    }

    @Test
    fun codigoDeServicoGanhaPontos() {
        assertEquals("14", Mascaras.codigoServico("14"))
        assertEquals("14.0", Mascaras.codigoServico("140"))
        assertEquals("14.01.01", Mascaras.codigoServico("140101"))
    }

    @Test
    fun valorLimpoTemDigitosEUmaVirgula() {
        assertEquals("", Mascaras.limparValor(""))
        assertEquals("150", Mascaras.limparValor("150"))
        assertEquals("150,5", Mascaras.limparValor("150.5"))
        assertEquals("150,50", Mascaras.limparValor("150,505"))
        assertEquals("1,23", Mascaras.limparValor("1,2,3"))
        // colado de um app em ingles: o ultimo separador e' o dos centavos (P2 3.4, varredura de 15/12)
        assertEquals("1234,56", Mascaras.limparValor("1,234.56"))
        assertEquals("1234,56", Mascaras.limparValor("1.234,56"))
        assertEquals("0,5", Mascaras.limparValor(",5"))
        assertEquals("0,", Mascaras.limparValor(","))
        assertEquals("12", Mascaras.limparValor("0012"))
        assertEquals("0", Mascaras.limparValor("000"))
        assertEquals("1234567890123", Mascaras.limparValor("12345678901234"))
        assertEquals("15", Mascaras.limparValor("R$ 15"))
    }

    @Test
    fun valorColadoComMilharNaoPerdeDigitos() {
        assertEquals("1234,56", Mascaras.limparValor("1.234,56"))
        assertEquals("1234,56", Mascaras.limparValor("R$ 1.234,56"))
        assertEquals("1234567,89", Mascaras.limparValor("1.234.567,89"))
        assertEquals("1234", Mascaras.limparValor("1.234"))
        assertEquals("1234567", Mascaras.limparValor("1.234.567"))
        // o valor guardado pelo motor (ponto decimal, sem milhar) continua o mesmo
        assertEquals("1234,50", Mascaras.limparValor("1234.50"))
        assertEquals("1234,5", Mascaras.limparValor("1.234.5"))
        assertEquals("0,50", Mascaras.limparValor("0.500"))
    }

    @Test
    fun valorMostraOMilharEOCompletoMostraOsCentavos() {
        assertEquals("", Mascaras.valor(""))
        assertEquals("150", Mascaras.valor("150"))
        assertEquals("1.234", Mascaras.valor("1234"))
        assertEquals("1.234.567,8", Mascaras.valor("1234567,8"))
        assertEquals("0,", Mascaras.valor("0,"))
        assertEquals("1.234,50", Mascaras.valorCompleto("1234,5"))
        assertEquals("150,00", Mascaras.valorCompleto("150"))
        assertEquals("0,50", Mascaras.valorCompleto("0,5"))
        assertEquals("", Mascaras.valorCompleto(""))
    }

    @Test
    fun cursorAndaEntreOLimpoEOMostrado() {
        val (ida, volta) = Mascaras.mapa("5299822", "529.982.2")
        // antes de cada caractere do limpo: a posicao dele no mostrado; no fim: o fim do mostrado
        assertArrayEquals(intArrayOf(0, 1, 2, 4, 5, 6, 8, 9), ida)
        // cada posicao do mostrado: quantos caracteres do limpo ficam antes dela
        assertArrayEquals(intArrayOf(0, 1, 2, 3, 3, 4, 5, 6, 6, 7), volta)
        // ida e volta devolve a mesma posicao no limpo
        for (k in 0.."5299822".length) assertEquals(k, volta[ida[k]])
    }

    @Test
    fun aMascaraSoInsereSeparadores() {
        // o limpo e' sempre subsequencia do mostrado: sem isso o cursor se perderia
        for (limpo in listOf("52998224725", "12ABC345000195", "140101", "1234567,89", "0,", "7")) {
            val mostrado = when {
                limpo.contains(',') || limpo.length == 1 -> Mascaras.valor(limpo)
                limpo.length == 6 -> Mascaras.codigoServico(limpo)
                else -> Mascaras.documento(limpo)
            }
            assertEquals(limpo, mostrado.filter { it !in "./-" })
            val (ida, _) = Mascaras.mapa(limpo, mostrado)
            limpo.forEachIndexed { i, c -> assertEquals(c, mostrado[ida[i]]) }
        }
    }
}
