// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

package io.github.admnwk.rustnf

import android.content.ActivityNotFoundException
import android.content.ClipData
import android.content.Context
import android.content.Intent
import android.net.Uri
import androidx.core.content.FileProvider
import java.io.File

/**
 * Entrega o PDF e o XML de uma nota a outros apps (visualizador de PDF, WhatsApp, e-mail).
 *
 * A nota fica na pasta privada do app. Para outro app ler, o arquivo e' COPIADO para `cache/compartilhar/` com um nome
 * legivel ("NFS-e 9.pdf") e entregue por um endereco temporario do FileProvider, so' para quem o recebe. O provedor
 * enxerga apenas essa pasta: o certificado e o resto da pasta privada nunca ficam ao alcance.
 */
internal object Arquivos {
    private const val PASTA = "compartilhar"
    private const val UM_DIA_MS = 24L * 60 * 60 * 1000

    private fun autoridade(contexto: Context) = "${contexto.packageName}.arquivos"

    /** O nome do arquivo para quem recebe: o numero da NFS-e, ou a chave quando o numero falta. */
    fun nome(numero: String, chave: String, extensao: String): String {
        val base = numero.filter(Char::isLetterOrDigit).ifEmpty { chave.filter(Char::isLetterOrDigit) }
        return "NFS-e $base.$extensao"
    }

    /** Copia o arquivo para a pasta de compartilhar e devolve o endereco que outro app pode ler. */
    fun preparar(contexto: Context, caminho: String, nome: String): Uri {
        val pasta = File(contexto.cacheDir, PASTA)
        pasta.mkdirs()
        // o que ficou de outros envios sai depois de um dia (o app que recebeu ja leu)
        val agora = System.currentTimeMillis()
        pasta.listFiles()?.filter { agora - it.lastModified() > UM_DIA_MS }?.forEach { it.delete() }
        val destino = File(pasta, nome)
        File(caminho).copyTo(destino, overwrite = true)
        return FileProvider.getUriForFile(contexto, autoridade(contexto), destino)
    }

    // `contexto` e' a tela do app (LocalContext): o visualizador e o envio abrem na mesma tarefa, e o Voltar
    // devolve ao app.

    /** Abre o PDF no visualizador do aparelho. `false` se nenhum app abre PDF. */
    fun abrirPdf(contexto: Context, uri: Uri): Boolean {
        val abrir = Intent(Intent.ACTION_VIEW)
            .setDataAndType(uri, "application/pdf")
            .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
        return try {
            contexto.startActivity(abrir)
            true
        } catch (_: ActivityNotFoundException) {
            false
        }
    }

    /** Abre a lista de apps para enviar o arquivo (WhatsApp, e-mail, Drive...). */
    fun compartilhar(contexto: Context, uri: Uri, tipo: String, assunto: String, texto: String, titulo: String) {
        val envio = Intent(Intent.ACTION_SEND).apply {
            type = tipo
            putExtra(Intent.EXTRA_STREAM, uri)
            putExtra(Intent.EXTRA_SUBJECT, assunto)
            putExtra(Intent.EXTRA_TEXT, texto)
            // a permissao de leitura vai junto do endereco, tambem pela lista de escolha
            clipData = ClipData.newRawUri(assunto, uri)
            addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
        }
        contexto.startActivity(Intent.createChooser(envio, titulo))
    }
}
