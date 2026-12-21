// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

package io.github.admnwk.rustnf

import androidx.compose.runtime.saveable.Saver
import androidx.compose.runtime.saveable.SaverScope
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import uniffi.rustnf_ffi.NotaMensal
import uniffi.rustnf_ffi.PedidoServico

class GuardadoTest {
    private val escopo = SaverScope { true }

    private fun <T> idaEVolta(guarda: Saver<T, ArrayList<String>>, v: T): T? {
        val guardado = with(guarda) { escopo.save(v) }
        // nulo aqui = "nada guardado": a tela voltaria com o valor inicial
        assertNotNull(guardado)
        return guarda.restore(guardado!!)
    }

    private fun mensal(apelido: String, feita: Boolean) = NotaMensal(
        apelido, "", "Cliente", "140101", "Servico", "10,00", 5.toUByte(), "2026-12", "2026-12-07", feita, false,
    )

    @Test
    fun oQueFaltaVoltaFaltando() {
        assertNull(idaEVolta(NotaBase.guarda, null))
        assertNull(idaEVolta(Desfecho.guarda, null))
        assertNull(idaEVolta(FormMensal.guarda, null))
    }

    @Test
    fun oGuardadoVoltaIgual() {
        assertEquals(NotaBase("chave", "12"), idaEVolta(NotaBase.guarda, NotaBase("chave", "12")))
        for (d in listOf(Desfecho("falhou\nduas linhas", false), Desfecho("saiu", true, "chave", "12"))) {
            assertEquals(d, idaEVolta(Desfecho.guarda, d))
        }
        val f = FormMensal("antigo", "apelido", "11222333000181", "nome", "140101", "descricao", "10,00", "5")
        assertEquals(f, idaEVolta(FormMensal.guarda, f))
        // o formulario novo, ainda vazio, continua aberto
        assertEquals(FormMensal(), idaEVolta(FormMensal.guarda, FormMensal()))
    }

    @Test
    fun oPedidoEDaMensalQuandoSoOValorMuda() {
        val m = mensal("a", feita = false)
        val p = PedidoServico(m.tomadorDocumento, m.tomadorNome, m.codigoServico, m.descricao, "99,00")
        assertTrue(m.mesmaNota(p))
        assertFalse(m.mesmaNota(p.copy(tomadorDocumento = "52998224725")))
        assertFalse(m.mesmaNota(p.copy(tomadorNome = "Outro")))
        assertFalse(m.mesmaNota(p.copy(codigoServico = "010101")))
        assertFalse(m.mesmaNota(p.copy(descricao = "Outra")))
    }

    @Test
    fun aMensalVoltaRelidaEAFeitaNaoVolta() {
        val aberta = mensal("a", feita = false)
        val relida = aberta.copy(valor = "20,00")
        assertEquals(relida, idaEVolta(guardaMensal { listOf(mensal("b", false), relida) }, aberta))
        assertNull(idaEVolta(guardaMensal { listOf(mensal("a", feita = true)) }, aberta))
        assertNull(idaEVolta(guardaMensal { emptyList() }, aberta))
        assertNull(idaEVolta(guardaMensal { listOf(aberta) }, null))
    }
}
