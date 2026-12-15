// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

package io.github.admnwk.rustnf

import org.junit.Assert.assertEquals
import org.junit.Test

class LembreteTest {
    private val hora = 60L * 60 * 1000
    private val umDia = 24 * hora
    private val inicio = 9 * hora // 9h de "hoje"
    private val janela = Lembrete.JANELA_MS

    @Test
    fun antesDasNoveFicaParaAJanelaDeHoje() {
        assertEquals(inicio to janela, Lembrete.proximaJanela(7 * hora, inicio, umDia, false))
    }

    /** Antes, abrir o app as 10h trocava o alarme de hoje pelo de amanha e o dia ficava sem aviso. */
    @Test
    fun abrirOAppDentroDaJanelaMantemOAvisoDeHoje() {
        val agora = 10 * hora
        assertEquals(agora to (inicio + janela - agora), Lembrete.proximaJanela(agora, inicio, umDia, false))
    }

    @Test
    fun depoisDoAvisoDeHojeOuDaJanelaFicaParaAmanha() {
        assertEquals((inicio + umDia) to janela, Lembrete.proximaJanela(10 * hora, inicio, umDia, true))
        assertEquals((inicio + umDia) to janela, Lembrete.proximaJanela(13 * hora, inicio, umDia, false))
    }
}
