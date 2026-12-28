// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

package io.github.admnwk.rustnf

import java.time.LocalDate
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class DonoTest {
    private val hoje = LocalDate.of(2026, 12, 27)

    @Test
    fun osDiasDoCertificadoContamDaValidadeAnotada() {
        assertEquals(0L, diasAte("2026-12-27", hoje))
        assertEquals(30L, diasAte("2027-01-26", hoje))
        assertEquals(-1L, diasAte("2026-12-26", hoje))
    }

    @Test
    fun aDataQueNaoSeLeNaoViraVencida() {
        assertNull(diasAte(null, hoje))
        assertNull(diasAte("", hoje))
        assertNull(diasAte("27/12/2026", hoje))
    }
}
