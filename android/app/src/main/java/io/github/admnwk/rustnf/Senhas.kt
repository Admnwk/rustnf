// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

package io.github.admnwk.rustnf

import android.content.Context
import android.os.Build
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyPermanentlyInvalidatedException
import android.security.keystore.KeyProperties
import android.util.Base64
import java.security.KeyStore
import java.security.UnrecoverableKeyException
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

/**
 * A senha do certificado, cifrada com uma chave AES que mora no Android Keystore (nunca sai do
 * aparelho nem do hardware seguro, quando ele existe). So' o texto cifrado fica nas preferencias
 * do app.
 *
 * Com [pedeDono], a chave e' outra: o proprio Keystore so' a deixa usar por alguns segundos depois de o titular do aparelho se
 * identificar (digital, rosto ou o PIN). Tirada a trava de tela do celular, o Android apaga essa chave, e o app volta a pedir a
 * senha do certificado.
 */
class Senhas(context: Context) {
    private val prefs = context.getSharedPreferences("senhas", Context.MODE_PRIVATE)

    /** A senha guardada so' se abre depois de o titular do aparelho se identificar. */
    val pedeDono: Boolean get() = guardadaComDono && !chaveDoDonoMorreu()

    /** A senha guardada com o titular do aparelho nao abre mais: a trava de tela foi tirada, e o Android apagou a chave. */
    val perdida: Boolean get() = guardadaComDono && chaveDoDonoMorreu()

    /** A pessoa ligou a opcao e nao desligou: vale para a proxima senha que se guardar, mesmo sem nenhuma guardada agora. */
    val querDono: Boolean get() = prefs.getBoolean(CAMPO_DONO, false)

    private val guardadaComDono: Boolean get() = querDono && temGuardada

    /** O CNPJ da empresa para a qual o certificado foi conferido ao ligar [pedeDono]; vazio se ele nao servia. */
    val conferidoPara: String? get() = prefs.getString(CAMPO_CONFERIDO, null)

    /** Ate' quando vale o certificado (`AAAA-MM-DD`), anotado ao ligar [pedeDono]: sem a senha nao da' para abri-lo e ver. */
    val validoAte: String? get() = prefs.getString(CAMPO_VALIDADE, null)

    private val temGuardada: Boolean get() = prefs.contains(CAMPO_IV) && prefs.contains(CAMPO_SENHA)

    /** Ha' senha para usar na hora de emitir (com [pedeDono], so' se sabe se ela abre depois da identificacao). */
    fun tem(): Boolean = pedeDono || ler() != null

    /** A senha, para o que a tela mostra sozinha ao abrir: `null` se ela pede o titular do aparelho. */
    fun lerSemPedir(): String? = if (pedeDono) null else ler()

    private fun chaveQueExiste(comTitular: Boolean): SecretKey? =
        KeyStore.getInstance(PROVEDOR).apply { load(null) }.getKey(if (comTitular) ALIAS_DONO else ALIAS, null) as? SecretKey

    /** So' a falha definitiva conta: faltar a identificacao, ou o Keystore ocupado, nao e' ter perdido a senha. */
    private fun chaveDoDonoMorreu(): Boolean = try {
        val chave = chaveQueExiste(comTitular = true)
        if (chave != null) {
            val iv = Base64.decode(prefs.getString(CAMPO_IV, "").orEmpty(), Base64.NO_WRAP)
            Cipher.getInstance(TRANSFORMACAO).init(Cipher.DECRYPT_MODE, chave, GCMParameterSpec(128, iv))
        }
        chave == null
    } catch (_: KeyPermanentlyInvalidatedException) {
        true
    } catch (_: UnrecoverableKeyException) {
        true
    } catch (_: Exception) {
        false
    }

    private fun chave(comTitular: Boolean): SecretKey {
        val alias = if (comTitular) ALIAS_DONO else ALIAS
        chaveQueExiste(comTitular)?.let { return it }
        val gerador = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, PROVEDOR)
        gerador.init(
            KeyGenParameterSpec.Builder(
                alias,
                KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT,
            )
                .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                .setKeySize(256)
                .apply { if (comTitular) soComODono() }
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

    /** Guarda a senha sem pedir o titular do aparelho para abrir. */
    fun guardar(senha: String) = gravar(senha, comTitular = false, validoAte = null, conferidoPara = null)

    /**
     * Guarda a senha para so' abrir com o titular do aparelho, que acabou de se identificar. `validoAte`: a validade do certificado;
     * `conferidoPara`: o CNPJ da empresa a que ele serve, vazio se nao serve.
     */
    fun guardarComDono(senha: String, validoAte: String, conferidoPara: String) {
        // a chave de antes pode ter morrido com a trava de tela que a pessoa tirou e pos de novo
        val semVolta = guardadaComDono
        apagarChave(ALIAS_DONO)
        try {
            gravar(senha, comTitular = true, validoAte = validoAte, conferidoPara = conferidoPara)
        } catch (e: Exception) {
            // a senha de antes dependia da chave apagada: fica sem nenhuma, e o app a pede na hora de emitir
            if (semVolta) apagarSoASenha()
            throw e
        }
    }

    private fun apagarChave(alias: String) {
        KeyStore.getInstance(PROVEDOR).apply { load(null) }.deleteEntry(alias)
    }

    private fun gravar(senha: String, comTitular: Boolean, validoAte: String?, conferidoPara: String?) {
        val cifra = Cipher.getInstance(TRANSFORMACAO)
        cifra.init(Cipher.ENCRYPT_MODE, chave(comTitular))
        val cifrado = cifra.doFinal(senha.toByteArray(Charsets.UTF_8))
        prefs.edit()
            .putString(CAMPO_IV, Base64.encodeToString(cifra.iv, Base64.NO_WRAP))
            .putString(CAMPO_SENHA, Base64.encodeToString(cifrado, Base64.NO_WRAP))
            .putBoolean(CAMPO_DONO, comTitular)
            .putString(CAMPO_VALIDADE, validoAte)
            .putString(CAMPO_CONFERIDO, conferidoPara)
            .apply()
    }

    /** A senha guardada; `null` se nao ha, se a chave do Keystore se perdeu ou se falta o titular do aparelho se identificar. */
    fun ler(): String? {
        val iv = prefs.getString(CAMPO_IV, null) ?: return null
        val cifrado = prefs.getString(CAMPO_SENHA, null) ?: return null
        return try {
            // uma chave nova no lugar da que se perdeu nao abre nada, e esconderia que a senha se perdeu
            val chave = chaveQueExiste(prefs.getBoolean(CAMPO_DONO, false)) ?: return null
            val cifra = Cipher.getInstance(TRANSFORMACAO)
            cifra.init(
                Cipher.DECRYPT_MODE,
                chave,
                GCMParameterSpec(128, Base64.decode(iv, Base64.NO_WRAP)),
            )
            String(cifra.doFinal(Base64.decode(cifrado, Base64.NO_WRAP)), Charsets.UTF_8)
        } catch (_: Exception) {
            null
        }
    }

    /** Tira a senha e conserva a opcao de pedir o titular do aparelho. */
    fun apagarSoASenha() {
        prefs.edit().remove(CAMPO_IV).remove(CAMPO_SENHA).remove(CAMPO_VALIDADE).remove(CAMPO_CONFERIDO).apply()
    }

    fun apagar() {
        prefs.edit().remove(CAMPO_IV).remove(CAMPO_SENHA).remove(CAMPO_DONO).remove(CAMPO_VALIDADE)
            .remove(CAMPO_CONFERIDO).apply()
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
        const val CAMPO_CONFERIDO = "conferido_para"
    }
}
