// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

package io.github.admnwk.rustnf

import android.Manifest
import android.app.AlarmManager
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.os.Build
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import androidx.core.content.ContextCompat
import java.util.Calendar
import uniffi.rustnf_ffi.Motor

/**
 * O lembrete da nota de todo mes: um alarme do sistema por dia (por volta das 9h, sem hora exata: o Android junta os
 * alarmes para poupar bateria) olha as notas mensais e avisa as que ja passaram do dia e nao foram feitas. Tocar no
 * aviso abre a nota preenchida; o app nunca emite sozinho.
 */
object Lembrete {
    const val CANAL = "notas_mensais"
    const val EXTRA_MENSAL = "io.github.admnwk.rustnf.MENSAL"
    private const val ACAO = "io.github.admnwk.rustnf.LEMBRETE"
    private const val HORA = 9
    private const val ID_NAO_LEU = 1

    /**
     * Agenda (ou reagenda) o alarme do proximo dia: entre 9h e 12h, quando o sistema achar melhor (o alarme diario
     * repetido ganha uma janela de 18 horas e podia avisar de madrugada). Um alarme por vez: o disparo agenda o
     * seguinte. Chamado ao abrir o app, ao salvar uma nota mensal, depois do boot e a cada disparo.
     */
    fun agendar(contexto: Context, disparou: Boolean = false) {
        val alarmes = contexto.getSystemService(AlarmManager::class.java) ?: return
        val prefs = contexto.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
        val hoje = java.time.LocalDate.now().toString()
        if (disparou) prefs.edit().putString(ULTIMO_DIA, hoje).commit()
        val inicioHoje = Calendar.getInstance().apply {
            set(Calendar.HOUR_OF_DAY, HORA)
            set(Calendar.MINUTE, 0)
            set(Calendar.SECOND, 0)
            set(Calendar.MILLISECOND, 0)
        }.timeInMillis
        val umDia = Calendar.getInstance().apply {
            timeInMillis = inicioHoje
            add(Calendar.DAY_OF_MONTH, 1)
        }.timeInMillis - inicioHoje
        val (comeco, janela) = proximaJanela(
            System.currentTimeMillis(),
            inicioHoje,
            umDia,
            prefs.getString(ULTIMO_DIA, null) == hoje,
        )
        alarmes.setWindow(AlarmManager.RTC_WAKEUP, comeco, janela, disparo(contexto))
    }

    /**
     * Quando o proximo alarme comeca e quanto dura a janela. Abrir o app (ou ligar o aparelho) DENTRO da janela de hoje,
     * antes de ela avisar, mantem o aviso de hoje: antes, o alarme de hoje era trocado pelo de amanha e o dia ficava sem
     * aviso. Depois do aviso de hoje (ou da janela), o de amanha.
     */
    internal fun proximaJanela(agora: Long, inicioHoje: Long, umDia: Long, jaAvisouHoje: Boolean): Pair<Long, Long> {
        val fimHoje = inicioHoje + JANELA_MS
        return when {
            agora < inicioHoje -> inicioHoje to JANELA_MS
            agora < fimHoje && !jaAvisouHoje -> agora to (fimHoje - agora)
            else -> (inicioHoje + umDia) to JANELA_MS
        }
    }

    internal const val JANELA_MS = 3L * 60 * 60 * 1000
    private const val PREFS = "lembrete"
    private const val ULTIMO_DIA = "ultimo_dia_avisado"

    private fun disparo(contexto: Context): PendingIntent = PendingIntent.getBroadcast(
        contexto,
        0,
        Intent(contexto, LembreteReceiver::class.java).setAction(ACAO),
        PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
    )

    /** O aparelho deixa o app avisar? (Android 13+ pede a permissao; antes, o usuario pode desligar nas configuracoes.) */
    fun podeAvisar(contexto: Context): Boolean =
        (Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU ||
            ContextCompat.checkSelfPermission(contexto, Manifest.permission.POST_NOTIFICATIONS) ==
            PackageManager.PERMISSION_GRANTED) &&
            NotificationManagerCompat.from(contexto).areNotificationsEnabled()

    private fun criarCanal(contexto: Context) {
        val canal = NotificationChannel(
            CANAL,
            contexto.getString(R.string.lembrete_canal),
            NotificationManager.IMPORTANCE_DEFAULT,
        ).apply { description = contexto.getString(R.string.lembrete_canal_descricao) }
        contexto.getSystemService(NotificationManager::class.java)?.createNotificationChannel(canal)
    }

    /** As notas mensais nao abriram: o dia sem aviso pareceria "nada a fazer". O toque abre o app, que mostra o erro. */
    private fun avisarQueNaoLeu(contexto: Context) {
        criarCanal(contexto)
        val abrir = PendingIntent.getActivity(
            contexto,
            ID_NAO_LEU,
            Intent(contexto, MainActivity::class.java)
                .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TOP or Intent.FLAG_ACTIVITY_SINGLE_TOP),
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )
        val aviso = NotificationCompat.Builder(contexto, CANAL)
            .setSmallIcon(R.drawable.ic_launcher_monochrome)
            .setContentTitle(contexto.getString(R.string.lembrete_nao_leu_titulo))
            .setContentText(contexto.getString(R.string.lembrete_nao_leu_texto))
            .setContentIntent(abrir)
            .setAutoCancel(true)
            .build()
        try {
            NotificationManagerCompat.from(contexto).notify(ID_NAO_LEU, aviso)
        } catch (_: SecurityException) {
            return // a permissao foi tirada entre a conferencia e o aviso
        }
    }

    /** Olha as notas mensais e avisa as devidas: um aviso por nota, trocado a cada dia (o mesmo id). */
    fun conferir(contexto: Context) {
        if (!podeAvisar(contexto)) return
        val lidas = runCatching { Motor.novo(contexto.filesDir.absolutePath).mensais() }
        if (lidas.isFailure) {
            avisarQueNaoLeu(contexto)
            return
        }
        // CALADO-OK: a falha ja' saiu acima, com o aviso de que nao leu
        val devidas = lidas.getOrDefault(emptyList()).filter { it.devida }
        if (devidas.isEmpty()) return
        criarCanal(contexto)
        val gestor = NotificationManagerCompat.from(contexto)
        for (m in devidas) {
            val abrir = PendingIntent.getActivity(
                contexto,
                m.apelido.hashCode(),
                Intent(contexto, MainActivity::class.java)
                    .putExtra(EXTRA_MENSAL, m.apelido)
                    .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TOP or Intent.FLAG_ACTIVITY_SINGLE_TOP),
                PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
            )
            val quem = m.tomadorNome.ifBlank { m.apelido }
            val aviso = NotificationCompat.Builder(contexto, CANAL)
                .setSmallIcon(R.drawable.ic_launcher_monochrome)
                .setContentTitle(contexto.getString(R.string.lembrete_titulo, quem))
                .setContentText(
                    if (m.valor.isEmpty()) {
                        contexto.getString(R.string.lembrete_texto_sem_valor, m.descricao)
                    } else {
                        contexto.getString(R.string.lembrete_texto, m.descricao, Mascaras.valorCompleto(Mascaras.limparValor(m.valor)))
                    },
                )
                .setContentIntent(abrir)
                .setAutoCancel(true)
                .build()
            try {
                gestor.notify(m.apelido.hashCode(), aviso)
            } catch (_: SecurityException) {
                return // a permissao foi tirada entre a conferencia e o aviso
            }
        }
    }

    /** Tira o aviso de uma nota mensal (feita, apagada ou aberta). */
    fun tirar(contexto: Context, apelido: String) {
        NotificationManagerCompat.from(contexto).cancel(apelido.hashCode())
    }
}

/** Recebe o alarme do dia e o fim do boot (o Android esquece os alarmes ao desligar). */
class LembreteReceiver : BroadcastReceiver() {
    override fun onReceive(contexto: Context, intent: Intent) {
        val pendente = goAsync()
        Thread {
            try {
                val disparo = intent.action != Intent.ACTION_BOOT_COMPLETED && intent.action != Intent.ACTION_MY_PACKAGE_REPLACED
                Lembrete.agendar(contexto, disparou = disparo)
                if (disparo) {
                    Lembrete.conferir(contexto)
                }
            } finally {
                pendente.finish()
            }
        }.start()
    }
}
