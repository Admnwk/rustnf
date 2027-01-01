// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

package io.github.admnwk.rustnf

import androidx.compose.runtime.saveable.Saver
import androidx.compose.runtime.saveable.SaverScope
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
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
        apelido, "", "Cliente", "140101", "Servico", "10,00", 5.toUByte(), "2026-12", "2026-12-07", feita, false, true,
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
        val f = FormMensal("antigo", "apelido", "11222333000181", "nome", "140101", "descricao", "10,00", "5", true)
        assertEquals(f, idaEVolta(FormMensal.guarda, f))
        // a retencao que ninguem respondeu continua sem resposta
        assertEquals(f.copy(issRetido = null), idaEVolta(FormMensal.guarda, f.copy(issRetido = null)))
        // o formulario novo, ainda vazio, continua aberto
        assertEquals(FormMensal(), idaEVolta(FormMensal.guarda, FormMensal()))
    }

    private fun pedido(m: NotaMensal, valor: String) =
        PedidoServico(m.tomadorDocumento, m.tomadorNome, m.codigoServico, m.descricao, valor, false)

    @Test
    fun aPendenteSeLigaAMensalQueElaE() {
        val m = mensal("a", feita = false)
        val hoje = "2026-12-21T10:00:00-03:00"
        assertEquals(m, mensalDoPedido(listOf(m), pedido(m, "10,00"), hoje))
        // o mesmo valor escrito de outro jeito
        assertEquals(m, mensalDoPedido(listOf(m), pedido(m, "10"), hoje))
        assertEquals(m, mensalDoPedido(listOf(m), pedido(m, "10,0"), hoje))
        // outro valor e' outra nota do mesmo cliente; a mensal sem valor aceita o que se informou no mes
        assertNull(mensalDoPedido(listOf(m), pedido(m, "99,00"), hoje))
        val semValor = m.copy(valor = "")
        assertEquals(semValor, mensalDoPedido(listOf(semValor), pedido(m, "99,00"), hoje))
        assertNull(mensalDoPedido(listOf(m), pedido(m, "10,00"), "2026-11-30T23:00:00-03:00"))
        assertNull(mensalDoPedido(listOf(m.copy(feita = true)), pedido(m, "10,00"), hoje))
        val p = pedido(m, "10,00")
        for (outro in listOf(
            p.copy(tomadorDocumento = "52998224725"), p.copy(tomadorNome = "Outro"), p.copy(codigoServico = "010101"),
            p.copy(descricao = "Outra"),
        )) {
            assertNull(mensalDoPedido(listOf(m), outro, hoje))
        }
    }

    /** Aberta pela mensal da Ana e trocada para o Bruno, a nota marcava a da Ana como feita. */
    @Test
    fun trocadoOClienteANotaJaNaoEADaMensal() {
        val m = mensal("a", feita = false).copy(tomadorDocumento = "52998224725")
        assertEquals(true, eDaMensal(m, m.tomadorDocumento, "outro jeito de escrever o nome"))
        assertEquals(false, eDaMensal(m, "12345678909", m.tomadorNome))
        val semDocumento = m.copy(tomadorDocumento = "")
        assertEquals(true, eDaMensal(semDocumento, "", " " + m.tomadorNome))
        assertEquals(false, eDaMensal(semDocumento, "", "Bruno"))
    }

    @Test
    fun entreDuasIguaisOValorDecideOuNenhuma() {
        val a = mensal("a", feita = false)
        val b = a.copy(apelido = "b", valor = "20,00")
        val hoje = "2026-12-21T10:00:00-03:00"
        assertEquals(a, mensalDoPedido(listOf(a, b), pedido(a, "10,00"), hoje))
        assertEquals(b, mensalDoPedido(listOf(a, b), pedido(a, "20,00"), hoje))
        assertNull(mensalDoPedido(listOf(a, b), pedido(a, "30,00"), hoje))
        assertNull(mensalDoPedido(listOf(a, b.copy(valor = "10,00")), pedido(a, "10,00"), hoje))
        // a que ja' esta feita nao passa a vez para a outra
        assertNull(mensalDoPedido(listOf(a.copy(feita = true), b), pedido(a, "10,00"), hoje))
    }

    @Test
    fun soSeDesisteDaPendenteVistaOuDaQueNaoSeLe() {
        assertEquals(true, podeDesistir(true) { Any() })
        assertEquals(false, podeDesistir(false) { Any() })
        assertEquals(true, podeDesistir(false) { null })
        assertEquals(true, podeDesistir(false) { error("ilegivel") })
    }

    @Test
    fun aMensalVoltaRelidaEAFeitaNaoVolta() {
        val aberta = mensal("a", feita = false)
        val relida = aberta.copy(valor = "20,00")
        assertEquals(relida, idaEVolta(guardaMensal { listOf(mensal("b", false), relida) }, aberta))
        assertNull(idaEVolta(guardaMensal { listOf(mensal("a", feita = true)) }, aberta))
        assertNull(idaEVolta(guardaMensal { emptyList() }, aberta))
        assertNull(idaEVolta(guardaMensal { listOf(aberta) }, null))
        // a leitura que falha fica com a copia guardada
        assertEquals(aberta, idaEVolta(guardaMensal { null }, aberta))
    }
}
