// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

package io.github.admnwk.rustnf

import android.app.Activity
import android.app.KeyguardManager
import android.content.Context
import android.hardware.biometrics.BiometricManager.Authenticators
import android.hardware.biometrics.BiometricPrompt
import android.os.Build
import android.os.CancellationSignal
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.annotation.RequiresApi
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import java.time.LocalDate
import java.time.format.DateTimeParseException
import java.time.temporal.ChronoUnit

/** O celular tem PIN, padrao ou senha na tela de bloqueio: sem isso nao ha' como saber quem e' o dono. */
internal fun temTravaDeTela(contexto: Context): Boolean =
    contexto.getSystemService(KeyguardManager::class.java)?.isDeviceSecure == true

/**
 * Pede a digital, o rosto ou o PIN do celular e chama o que foi pedido so' se o dono se identificou; quem desiste volta a' tela
 * como estava. No Android 11 em diante e' o dialogo de biometria do sistema; antes dele, a tela de bloqueio do aparelho.
 */
@Composable
internal fun lembrarDono(): (depois: () -> Unit) -> Unit {
    val contexto = LocalContext.current
    val titulo = stringResource(R.string.dono_titulo)
    val texto = stringResource(R.string.dono_texto)
    var espera by remember { mutableStateOf<(() -> Unit)?>(null) }
    val telaDeBloqueio = rememberLauncherForActivityResult(ActivityResultContracts.StartActivityForResult()) { r ->
        val depois = espera
        espera = null
        if (r.resultCode == Activity.RESULT_OK) depois?.invoke()
    }
    return { depois ->
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            dialogoDoSistema(contexto, titulo, texto, depois)
        } else {
            @Suppress("DEPRECATION")
            val pedido = contexto.getSystemService(KeyguardManager::class.java)
                ?.createConfirmDeviceCredentialIntent(titulo, texto)
            if (pedido == null) {
                // a trava de tela foi tirada: o Keystore ja' nao abre a senha, e quem chamou pede a do certificado
                depois()
            } else {
                espera = depois
                telaDeBloqueio.launch(pedido)
            }
        }
    }
}

@RequiresApi(Build.VERSION_CODES.R)
private fun dialogoDoSistema(contexto: Context, titulo: String, texto: String, depois: () -> Unit) {
    if (!temTravaDeTela(contexto)) {
        depois()
        return
    }
    BiometricPrompt.Builder(contexto)
        .setTitle(titulo)
        .setDescription(texto)
        .setAllowedAuthenticators(Authenticators.BIOMETRIC_STRONG or Authenticators.DEVICE_CREDENTIAL)
        .build()
        .authenticate(
            CancellationSignal(),
            contexto.mainExecutor,
            object : BiometricPrompt.AuthenticationCallback() {
                override fun onAuthenticationSucceeded(result: BiometricPrompt.AuthenticationResult?) = depois()
            },
        )
}

/** Quantos dias faltam para a data `AAAA-MM-DD` (negativo: ja' passou); `null` se ela nao se le. */
internal fun diasAte(data: String?, hoje: LocalDate): Long? = try {
    data?.let { ChronoUnit.DAYS.between(hoje, LocalDate.parse(it)) }
} catch (_: DateTimeParseException) {
    null
}
