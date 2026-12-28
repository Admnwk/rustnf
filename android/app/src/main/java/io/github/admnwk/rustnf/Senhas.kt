// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

package io.github.admnwk.rustnf

import android.content.Context
import android.os.Build
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.Base64
import java.security.KeyStore
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

/**
 * A senha do certificado, cifrada com uma chave AES que mora no Android Keystore (nunca sai do
 * aparelho nem do hardware seguro, quando ele existe). So' o texto cifrado fica nas preferencias
 * do app.
 *
 * Com [pedeDono], a chave e' outra: o proprio Keystore so' a deixa usar por alguns segundos depois de o dono do aparelho se
 * identificar (digital, rosto ou o PIN). Tirada a trava de tela do celular, o Android apaga essa chave, e o app volta a pedir a
 * senha do certificado.
 */
class Senhas(context: Context) {
    private val prefs = context.getSharedPreferences("senhas", Context.MODE_PRIVATE)

    /** A senha guardada so' se abre depois de o dono do aparelho se identificar. */
    val pedeDono: Boolean get() = prefs.getBoolean(CAMPO_DONO, false) && temGuardada

    /** Ate' quando vale o certificado (`AAAA-MM-DD`), anotado ao ligar [pedeDono]: sem a senha nao da' para abri-lo e ver. */
    val validoAte: String? get() = prefs.getString(CAMPO_VALIDADE, null)

    private val temGuardada: Boolean get() = prefs.contains(CAMPO_IV) && prefs.contains(CAMPO_SENHA)

    /** Ha' senha para usar na hora de emitir (com [pedeDono], so' se sabe se ela abre depois da identificacao). */
    fun tem(): Boolean = pedeDono || ler() != null

    /** A senha, para o que a tela mostra sozinha ao abrir: `null` se ela pede o dono do aparelho. */
    fun lerSemPedir(): String? = if (pedeDono) null else ler()

    private fun chave(dono: Boolean): SecretKey {
        val ks = KeyStore.getInstance(PROVEDOR).apply { load(null) }
        val alias = if (dono) ALIAS_DONO else ALIAS
        (ks.getKey(alias, null) as? SecretKey)?.let { return it }
        val gerador = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, PROVEDOR)
        gerador.init(
            KeyGenParameterSpec.Builder(
                alias,
                KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT,
            )
                .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                .setKeySize(256)
                .apply { if (dono) soComODono() }
                .build(),
        )
        return gerador.generateKey()
    }

    private fun KeyGenParameterSpec.Builder.soComODono() {
        setUserAuthenticationRequired(true)
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            setUserAuthenticationParameters(
                SEGUNDOS_DO_DONO,
                KeyProperties.AUTH_BIOMETRIC_STRONG or KeyProperties.AUTH_DEVICE_CREDENTIAL,
            )
        } else {
            @Suppress("DEPRECATION")
            setUserAuthenticationValidityDurationSeconds(SEGUNDOS_DO_DONO)
        }
    }

    /** Guarda a senha sem pedir o dono do aparelho para abrir. */
    fun guardar(senha: String) = gravar(senha, dono = false, validoAte = null)

    /** Guarda a senha para so' abrir com o dono do aparelho, que acabou de se identificar. `validoAte`: a validade do certificado. */
    fun guardarComDono(senha: String, validoAte: String) {
        // a chave de antes pode ter morrido com a trava de tela que a pessoa tirou e pos de novo
        apagarChave(ALIAS_DONO)
        gravar(senha, dono = true, validoAte = validoAte)
    }

    private fun apagarChave(alias: String) {
        KeyStore.getInstance(PROVEDOR).apply { load(null) }.deleteEntry(alias)
    }

    private fun gravar(senha: String, dono: Boolean, validoAte: String?) {
        val cifra = Cipher.getInstance(TRANSFORMACAO)
        cifra.init(Cipher.ENCRYPT_MODE, chave(dono))
        val cifrado = cifra.doFinal(senha.toByteArray(Charsets.UTF_8))
        prefs.edit()
            .putString(CAMPO_IV, Base64.encodeToString(cifra.iv, Base64.NO_WRAP))
            .putString(CAMPO_SENHA, Base64.encodeToString(cifrado, Base64.NO_WRAP))
            .putBoolean(CAMPO_DONO, dono)
            .putString(CAMPO_VALIDADE, validoAte)
            .apply()
    }

    /** A senha guardada; `null` se nao ha, se a chave do Keystore se perdeu ou se falta o dono do aparelho se identificar. */
    fun ler(): String? {
        val iv = prefs.getString(CAMPO_IV, null) ?: return null
        val cifrado = prefs.getString(CAMPO_SENHA, null) ?: return null
        return try {
            val cifra = Cipher.getInstance(TRANSFORMACAO)
            cifra.init(
                Cipher.DECRYPT_MODE,
                chave(prefs.getBoolean(CAMPO_DONO, false)),
                GCMParameterSpec(128, Base64.decode(iv, Base64.NO_WRAP)),
            )
            String(cifra.doFinal(Base64.decode(cifrado, Base64.NO_WRAP)), Charsets.UTF_8)
        } catch (_: Exception) {
            null
        }
    }

    fun apagar() {
        prefs.edit().remove(CAMPO_IV).remove(CAMPO_SENHA).remove(CAMPO_DONO).remove(CAMPO_VALIDADE).apply()
    }

    private companion object {
        const val PROVEDOR = "AndroidKeyStore"
        const val ALIAS = "rustnf_senha_certificado"
        const val ALIAS_DONO = "rustnf_senha_certificado_dono"

        // so' o tempo de abrir a senha depois da identificacao: cada emissao pede a sua
        const val SEGUNDOS_DO_DONO = 10
        const val TRANSFORMACAO = "AES/GCM/NoPadding"
        const val CAMPO_IV = "iv"
        const val CAMPO_SENHA = "senha"
        const val CAMPO_DONO = "pede_dono"
        const val CAMPO_VALIDADE = "valido_ate"
    }
}
