// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

package io.github.admnwk.rustnf

import android.graphics.Color as CorAndroid
import android.content.Intent
import android.net.Uri
import android.os.Bundle
import android.view.WindowManager
import androidx.activity.ComponentActivity
import androidx.activity.SystemBarStyle
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material.icons.filled.Check
import androidx.compose.material.icons.filled.Delete
import androidx.compose.material.icons.automirrored.filled.KeyboardArrowRight
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.Checkbox
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.RadioButton
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Text
import androidx.compose.material3.TopAppBar
import androidx.compose.material3.TopAppBarDefaults
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.runtime.DisposableEffect
import androidx.compose.material3.Switch
import androidx.compose.ui.semantics.Role
import androidx.compose.runtime.Composable
import androidx.compose.runtime.MutableState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.Saver
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringArrayResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.input.VisualTransformation
import androidx.annotation.StringRes
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.DialogProperties
import androidx.compose.ui.window.SecureFlagPolicy
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import uniffi.rustnf_ffi.Empresa
import uniffi.rustnf_ffi.ErroMotor
import uniffi.rustnf_ffi.LimiteMei
import uniffi.rustnf_ffi.Motor
import uniffi.rustnf_ffi.NotaEmitida
import uniffi.rustnf_ffi.NotaMensal
import uniffi.rustnf_ffi.PedidoServico
import uniffi.rustnf_ffi.ResumoCertificado
import uniffi.rustnf_ffi.Tributos
import uniffi.rustnf_ffi.Motivo
import uniffi.rustnf_ffi.cnpjValido
import uniffi.rustnf_ffi.justificativaMaximo
import uniffi.rustnf_ffi.justificativaMinimo
import uniffi.rustnf_ffi.motivosCancelamento
import uniffi.rustnf_ffi.motivosSubstituicao
import uniffi.rustnf_ffi.codigoServico as codigoServicoNacional
import uniffi.rustnf_ffi.cpfValido
import uniffi.rustnf_ffi.municipio as municipioDoCodigo
import uniffi.rustnf_ffi.procurarCodigosServico
import uniffi.rustnf_ffi.procurarMunicipios
import uniffi.rustnf_ffi.versao

class MainActivity : ComponentActivity() {
    // o apelido da nota mensal cujo aviso foi tocado: a tela Emitir abre com ela
    private val avisoTocado = mutableStateOf<String?>(null)

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        // a barra de cima e' sempre escura (azul-petroleo): icones claros na barra de status nos dois temas
        enableEdgeToEdge(statusBarStyle = SystemBarStyle.dark(CorAndroid.TRANSPARENT))
        val motor = Motor.novo(filesDir.absolutePath)
        val senhas = Senhas(applicationContext)
        Lembrete.agendar(applicationContext)
        if (savedInstanceState == null) avisoTocado.value = intent?.getStringExtra(Lembrete.EXTRA_MENSAL)
        setContent {
            TemaRustnf {
                App(motor, senhas, avisoTocado)
            }
        }
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        intent.getStringExtra(Lembrete.EXTRA_MENSAL)?.let { avisoTocado.value = it }
    }
}

private enum class Tela(@get:StringRes val titulo: Int) {
    INICIO(R.string.app_name),
    EMPRESA(R.string.passo1_titulo),
    CERTIFICADO(R.string.passo2_titulo),
    EMITIR(R.string.passo3_titulo),
    NOTAS(R.string.notas_titulo),
    MENSAIS(R.string.mensais_titulo),
}

/** A mensagem de uma falha do motor, ou o texto generico para o que nao veio dele. */
internal fun mensagem(e: Throwable, generico: String): String = when (e) {
    is ErroMotor.Falha -> e.mensagem
    else -> generico
}

/**
 * Ha uma emissao no ar NESTE PROCESSO (nao so' nesta tela: a Activity recriada encontra o pedido da anterior ainda
 * correndo). Com ela nao se sai da tela Emitir: reaberta, ela viria com o formulario cheio e sem o desfecho, e o segundo
 * toque em Emitir seria outra nota.
 */
private val emitindo = mutableStateOf(false)

/** Ha' um formulario (Emitir ou Sua empresa) com o que a pessoa digitou e ainda nao foi enviado nem salvo. */
private val digitado = mutableStateOf(false)

/**
 * Uma janela com o que a pessoa digitou: enquanto ela estiver aberta e com [mudou], o aviso tocado espera, em vez de trocar de tela e
 * jogar fora o que esta' nela.
 */
@Composable
internal fun SegurarOAviso(mudou: Boolean) {
    androidx.compose.runtime.SideEffect { digitado.value = mudou }
    androidx.compose.runtime.DisposableEffect(Unit) { onDispose { digitado.value = false } }
}

/** Como terminou o ultimo envio deste processo: a tela recriada no meio dele mostra o desfecho de verdade. */
private var desfechoDoEnvio: Desfecho? = null

/** Ha uma nota a caminho da Receita: a pendente dela ja' esta gravada, e nao e' um envio interrompido. */
private var notaNoAr = false

/** Como terminou o ultimo cancelamento (ou a conferencia dele) deste processo e, se a Receita nao respondeu, a nota a conferir. */
private var desfechoDoCancelamento: Pair<Desfecho, NotaBase?>? = null

/** Muda no fim de cada envio: o que falha antes de a tela redesenhar nao chega a mudar `emitindo` para ela. */
private val enviosTerminados = mutableIntStateOf(0)

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun App(motor: Motor, senhas: Senhas, avisoTocado: MutableState<String?>) {
    val contexto = LocalContext.current
    // a tela aberta e o que ela preenche voltam se o Android encerrar o app em segundo plano (Guardado.kt)
    val guardaDaMensal = remember { guardaMensal { runCatching { motor.mensais() }.getOrNull() } }
    var tela by rememberSaveable { mutableStateOf(Tela.INICIO) }
    // muda a cada gravacao para a tela inicial reler o estado
    var versaoEstado by remember { mutableIntStateOf(0) }
    // a nota cujos dados a tela Emitir usa (vinda de Notas emitidas) e se a nota nova a substitui ou so' a repete
    var base by rememberSaveable(stateSaver = NotaBase.guarda) { mutableStateOf(null) }
    var substituir by rememberSaveable { mutableStateOf(false) }
    // a nota de todo mes que a tela Emitir preenche, e os dados de uma nota emitida para comecar uma nota mensal
    var mensal by rememberSaveable(stateSaver = guardaDaMensal) { mutableStateOf(null) }
    var semente by remember { mutableStateOf<PedidoServico?>(null) }
    // muda quando o aviso de uma nota mensal e' tocado: a tela Emitir, mesmo ja aberta, se preenche de novo
    var abertura by rememberSaveable { mutableIntStateOf(0) }
    var perguntarAoVoltar by remember { mutableStateOf(false) }
    val voltar = {
        if (!emitindo.value) {
            digitado.value = false
            versaoEstado++
            base = null
            mensal = null
            semente = null
            tela = Tela.INICIO
        }
    }
    // o aviso tocado abre a tela Emitir com a nota mensal dele
    androidx.compose.runtime.LaunchedEffect(avisoTocado.value, tela, digitado.value) {
        val apelido = avisoTocado.value ?: return@LaunchedEffect
        // tocado com um pedido no ar (ou com um formulario preenchido), espera: abre quando o usuario sair da tela
        if (emitindo.value || digitado.value) return@LaunchedEffect
        // zerar o aviso so' no fim: a troca da chave reinicia este efeito e cancelaria a busca abaixo
        val achada = withContext(Dispatchers.IO) {
            runCatching { motor.mensais() }.getOrDefault(emptyList()).firstOrNull { it.apelido == apelido }
        }
        if (emitindo.value || digitado.value) return@LaunchedEffect
        Lembrete.tirar(contexto, apelido)
        // reaberto pelos recentes, o aviso antigo volta com a nota ja' feita: a lista mostra que ela saiu
        if (achada != null && !achada.feita) {
            base = null
            substituir = false
            mensal = achada
            abertura++
            tela = Tela.EMITIR
        } else {
            tela = Tela.MENSAIS
        }
        avisoTocado.value = null
    }
    // o gesto de voltar (e a seta) apagava o formulario preenchido sem perguntar
    val sair = { if (digitado.value && !emitindo.value) perguntarAoVoltar = true else voltar() }
    BackHandler(enabled = tela != Tela.INICIO) { sair() }
    if (perguntarAoVoltar) {
        AlertDialog(
            onDismissRequest = { perguntarAoVoltar = false },
            title = { Text(stringResource(R.string.descartar_titulo)) },
            text = { Text(stringResource(R.string.descartar_texto)) },
            confirmButton = {
                BotaoDeTexto(onClick = { perguntarAoVoltar = false; voltar() }) { Text(stringResource(R.string.descartar_sim)) }
            },
            dismissButton = {
                BotaoDeTexto(onClick = { perguntarAoVoltar = false }) { Text(stringResource(R.string.descartar_nao)) }
            },
        )
    }
    val cores = MaterialTheme.colorScheme
    val escuro = isSystemInDarkTheme()
    Scaffold(
        topBar = {
            TopAppBar(
                title = { Text(stringResource(tela.titulo)) },
                navigationIcon = {
                    if (tela != Tela.INICIO) {
                        IconButton(onClick = sair, enabled = !emitindo.value) {
                            Icon(Icons.AutoMirrored.Filled.ArrowBack, contentDescription = stringResource(R.string.voltar))
                        }
                    }
                },
                colors = TopAppBarDefaults.topAppBarColors(
                    containerColor = if (escuro) cores.primaryContainer else cores.primary,
                    titleContentColor = if (escuro) cores.onPrimaryContainer else cores.onPrimary,
                    navigationIconContentColor = if (escuro) cores.onPrimaryContainer else cores.onPrimary,
                ),
            )
        },
        // a barra de cima cuida do topo; o resto (lados, barra de navegacao, teclado) vai no conteudo
        contentWindowInsets = WindowInsets(0, 0, 0, 0),
    ) { margens ->
        Column(
            modifier = Modifier
                .fillMaxSize()
                .padding(margens)
                .windowInsetsPadding(WindowInsets.safeDrawing.only(WindowInsetsSides.Horizontal + WindowInsetsSides.Bottom))
                .verticalScroll(rememberScrollState())
                .padding(20.dp),
            verticalArrangement = Arrangement.spacedBy(14.dp),
        ) {
            when (tela) {
                Tela.INICIO -> Inicio(motor, senhas, versaoEstado) { tela = it }
                Tela.EMPRESA -> TelaEmpresa(motor, voltar)
                Tela.CERTIFICADO -> TelaCertificado(motor, senhas)
                Tela.EMITIR -> TelaEmitir(motor, senhas, guardaDaMensal, abertura, base, substituir, mensal)
                Tela.NOTAS -> TelaNotas(
                    motor, senhas,
                    repetirTodoMes = { p ->
                        semente = p
                        tela = Tela.MENSAIS
                    },
                ) { n, trocar -> base = NotaBase(n); substituir = trocar; mensal = null; tela = Tela.EMITIR }
                Tela.MENSAIS -> TelaMensais(motor, semente) { m ->
                    base = null
                    substituir = false
                    mensal = m
                    tela = Tela.EMITIR
                }
            }
        }
    }
}

@Composable
private fun Passo(numero: Int, titulo: String, estado: String, pronto: Boolean, habilitado: Boolean, abrir: () -> Unit) {
    val cores = MaterialTheme.colorScheme
    Card(
        modifier = Modifier
            .fillMaxWidth()
            .clickable(enabled = habilitado, onClick = abrir),
        colors = when {
            pronto -> CardDefaults.cardColors(containerColor = cores.tertiaryContainer, contentColor = cores.onTertiaryContainer)
            !habilitado -> CardDefaults.cardColors(
                containerColor = cores.surfaceVariant.copy(alpha = 0.4f),
                contentColor = cores.onSurface.copy(alpha = 0.45f),
            )
            else -> CardDefaults.cardColors()
        },
    ) {
        Row(Modifier.padding(16.dp), verticalAlignment = Alignment.CenterVertically) {
            // selo do passo: o numero, ou o visto quando ja esta pronto
            Box(
                Modifier
                    .size(36.dp)
                    .background(
                        when {
                            pronto -> cores.tertiary
                            habilitado -> cores.primary
                            else -> cores.outline.copy(alpha = 0.5f)
                        },
                        CircleShape,
                    ),
                contentAlignment = Alignment.Center,
            ) {
                val sobre = if (pronto) cores.onTertiary else cores.onPrimary
                if (pronto) {
                    Icon(Icons.Filled.Check, contentDescription = null, tint = sobre)
                } else {
                    Text("$numero", color = sobre, style = MaterialTheme.typography.titleMedium)
                }
            }
            Column(Modifier.padding(start = 16.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                Text(titulo, style = MaterialTheme.typography.titleMedium)
                Text(estado, style = MaterialTheme.typography.bodyMedium)
            }
        }
    }
}

@Composable
private fun Inicio(motor: Motor, senhas: Senhas, versaoEstado: Int, ir: (Tela) -> Unit) {
    val generico = stringResource(R.string.falha_generica)
    val empresaLida = remember(versaoEstado) { runCatching { motor.empresa() } }
    // a nota que ainda esta' no ar nao e' uma nota sem confirmacao: rele no fim do envio
    val pendenteLido = remember(versaoEstado, enviosTerminados.intValue) { runCatching { if (notaNoAr) null else motor.pendente() } }
    val notasLidas = remember(versaoEstado) { runCatching { motor.notasEmitidas().size } }
    val empresa = empresaLida.getOrNull()
    val temCertificado = remember(versaoEstado) { motor.temCertificado() }
    val temSenha = remember(versaoEstado) { senhas.tem() }
    // a senha que so' abre com o titular do aparelho nao se le aqui: vale a validade anotada quando ele ligou isso
    val pedeDono = remember(versaoEstado) { senhas.pedeDono }
    val diasComDono = remember(versaoEstado) { diasAte(senhas.validoAte, java.time.LocalDate.now()) }
    // ter o arquivo e a senha nao basta: o A1 vencido aparecia como pronto. Sem a senha guardada nao da' para abri-lo aqui
    var certificado by remember(versaoEstado) { mutableStateOf<Result<ResumoCertificado>?>(null) }
    androidx.compose.runtime.LaunchedEffect(versaoEstado) {
        val s = senhas.lerSemPedir() ?: return@LaunchedEffect
        if (temCertificado) certificado = withContext(Dispatchers.IO) { runCatching { motor.certificado(s) } }
    }
    val perdida = remember(versaoEstado) { senhas.perdida }
    val certificadoOk =
        if (pedeDono) certificadoServe(diasComDono, senhas.conferidoPara, empresa?.cnpj.orEmpty()) else certificado?.getOrNull()?.ok
    val temEmpresa = empresa != null && empresa.cnpj.isNotEmpty()
    // ME/EPP e nao optante: sem o regime de apuracao ou o percentual de tributos a Receita recusa toda nota
    val faltaLida = remember(versaoEstado) { runCatching { motor.faltaNaEmpresa() } }
    val faltaNaEmpresa = faltaLida.getOrNull()
    val empresaPronta = temEmpresa && faltaLida.isSuccess && faltaNaEmpresa == null
    Text(stringResource(R.string.inicio_subtitulo), style = MaterialTheme.typography.bodyLarge)
    // a leitura que falhou nao vira "empresa nao configurada", "0 notas" ou a falta do aviso de pendente, calada
    listOf(empresaLida, faltaLida, pendenteLido, notasLidas)
        .firstNotNullOfOrNull { it.exceptionOrNull() }
        ?.let { Aviso(mensagem(it, generico), true) }
    if (empresa != null && temEmpresa) {
        Text(
            stringResource(if (empresa.producao) R.string.ambiente_producao else R.string.ambiente_teste),
            style = MaterialTheme.typography.labelLarge,
            color = if (empresa.producao) MaterialTheme.colorScheme.error else MaterialTheme.colorScheme.primary,
        )
    }
    Passo(
        1, stringResource(R.string.passo1_titulo),
        when {
            empresa == null || !temEmpresa -> stringResource(R.string.passo1_falta)
            faltaNaEmpresa != null -> stringResource(R.string.passo1_incompleta, faltaNaEmpresa)
            else -> stringResource(R.string.passo1_pronto, empresa.nome, Mascaras.documento(empresa.cnpj))
        },
        empresaPronta, true,
    ) { ir(Tela.EMPRESA) }
    Passo(
        2, stringResource(R.string.passo2_titulo),
        when {
            !temCertificado -> stringResource(R.string.passo2_sem_certificado)
            perdida -> stringResource(R.string.dono_perdida)
            !temSenha -> stringResource(R.string.passo2_sem_senha)
            pedeDono && diasComDono != null && diasComDono < 0 ->
                stringResource(R.string.passo2_vencido, dataParaTela(senhas.validoAte.orEmpty()))
            pedeDono && certificadoOk != true -> stringResource(R.string.passo2_dono_conferir)
            pedeDono && diasComDono != null && diasComDono <= 30 ->
                pluralStringResource(R.plurals.passo2_dono_vence, diasComDono.toInt(), diasComDono.toInt())
            pedeDono -> stringResource(R.string.passo2_dono)
            else -> certificado?.fold(
                { r -> if (r.ok && r.avisos.isEmpty()) stringResource(R.string.passo2_pronto) else (listOf(r.frase) + r.avisos).joinToString("\n") },
                { mensagem(it, generico) },
            ) ?: stringResource(R.string.passo2_conferindo)
        },
        temCertificado && certificadoOk == true, true,
    ) { ir(Tela.CERTIFICADO) }
    // sem a senha guardada, ela e' pedida na hora de emitir; com ela, o certificado que nao abre ou venceu segura o passo 3
    val podeEmitir = empresaPronta && temCertificado && (!temSenha || certificadoOk == true)
    val pendente = pendenteLido.getOrNull()
    val quantasNotas = notasLidas.getOrDefault(0)
    if (pendente != null) {
        Card(
            colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.errorContainer),
            modifier = Modifier
                .fillMaxWidth()
                .clickable(enabled = podeEmitir) { ir(Tela.EMITIR) },
        ) {
            Text(stringResource(R.string.pendente_inicio), modifier = Modifier.padding(14.dp))
        }
    }
    Passo(
        3, stringResource(R.string.passo3_titulo),
        stringResource(if (podeEmitir) R.string.passo3_pronto else R.string.passo3_falta),
        false, podeEmitir,
    ) { ir(Tela.EMITIR) }
    if (temEmpresa && empresa.opSimples.toInt() == 2) {
        var aberturas by remember { mutableIntStateOf(0) }
        val limiteLido = remember(versaoEstado, aberturas) { runCatching { motor.limiteMei() } }
        // sem a conta, o cartao sumia calado: a pessoa nao sabia que passou do teto
        limiteLido.exceptionOrNull()?.let { Aviso(stringResource(R.string.mei_nao_leu, mensagem(it, generico)), true) }
        limiteLido.getOrNull()?.let {
            CartaoLimiteMei(it, empresa.producao) { mes ->
                val r = runCatching { motor.definirAberturaDoMei(mes.toUInt()) }
                aberturas++
                r.exceptionOrNull()?.let { mensagem(it, generico) }
            }
        }
    }
    if (temEmpresa) {
        Card(
            modifier = Modifier
                .fillMaxWidth()
                .clickable { ir(Tela.NOTAS) },
        ) {
            Row(Modifier.padding(16.dp), verticalAlignment = Alignment.CenterVertically) {
                Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                    Text(stringResource(R.string.notas_titulo), style = MaterialTheme.typography.titleMedium)
                    Text(
                        if (quantasNotas == 0) {
                            stringResource(R.string.notas_nenhuma)
                        } else {
                            pluralStringResource(R.plurals.notas_contagem, quantasNotas, quantasNotas)
                        },
                        style = MaterialTheme.typography.bodyMedium,
                    )
                }
                Icon(Icons.AutoMirrored.Filled.KeyboardArrowRight, contentDescription = null)
            }
        }
        CartaoMensais(motor, versaoEstado) { ir(Tela.MENSAIS) }
    }
    Text(
        stringResource(R.string.versao, versao()),
        style = MaterialTheme.typography.labelSmall,
        color = MaterialTheme.colorScheme.onSurfaceVariant,
    )
}

/** O faturamento do ano contra o teto do MEI: barra, frase da faixa e o que a soma nao enxerga. */
@Composable
private fun CartaoLimiteMei(l: LimiteMei, producao: Boolean, definirAbertura: (Int) -> String?) {
    var escolhendo by remember { mutableStateOf(false) }
    var falhou by remember { mutableStateOf<String?>(null) }
    val meses = stringArrayResource(R.array.meses)
    val abriuEm = l.abriuEm.toInt()
    val cores = MaterialTheme.colorScheme
    val (fundo, frente, frase) = when (l.faixa) {
        "folga" -> Triple(cores.surfaceVariant, cores.onSurfaceVariant, stringResource(R.string.mei_folga, l.falta))
        "perto" -> Triple(cores.secondaryContainer, cores.onSecondaryContainer, stringResource(R.string.mei_perto, l.falta))
        "acima" -> Triple(cores.errorContainer, cores.onErrorContainer, stringResource(R.string.mei_acima))
        else -> Triple(
            cores.errorContainer, cores.onErrorContainer,
            stringResource(if (abriuEm > 0) R.string.mei_muito_acima_abertura else R.string.mei_muito_acima),
        )
    }
    Card(
        colors = CardDefaults.cardColors(containerColor = fundo, contentColor = frente),
        modifier = Modifier.fillMaxWidth(),
    ) {
        Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
            Text(stringResource(R.string.mei_titulo, l.ano), style = MaterialTheme.typography.titleMedium)
            Text(stringResource(R.string.mei_valores, l.faturado, l.teto, l.percentual.toInt()))
            LinearProgressIndicator(
                progress = { (l.percentual.toFloat() / 100f).coerceIn(0f, 1f) },
                color = if (l.faixa == "folga") cores.primary else cores.error,
                // o trilho padrao e' o `secondaryContainer`, a cor do cartao na faixa "perto": sumiria nele
                trackColor = frente.copy(alpha = 0.24f),
                modifier = Modifier.fillMaxWidth(),
            )
            Text(frase, style = MaterialTheme.typography.bodyMedium)
            if (l.ilegiveis > 0u) {
                Text(
                    stringResource(R.string.mei_ilegiveis, l.ilegiveis.toInt()),
                    color = cores.error,
                    style = MaterialTheme.typography.bodyMedium,
                )
            }
            Text(
                buildString {
                    append(stringResource(R.string.mei_so_deste_aparelho))
                    if (!producao) append(" " + stringResource(R.string.mei_ambiente_teste))
                    append(
                        " " + if (abriuEm > 0) {
                            stringResource(R.string.mei_proporcional, meses[abriuEm - 1], l.mensalAbertura)
                        } else {
                            stringResource(R.string.mei_abertura, l.mensalAbertura)
                        },
                    )
                    append(" (" + l.fonte + ")")
                },
                style = MaterialTheme.typography.bodySmall,
            )
            BotaoDeTexto(onClick = { escolhendo = true }) {
                Text(stringResource(if (abriuEm > 0) R.string.mei_mudar_abertura else R.string.mei_dizer_abertura))
            }
            falhou?.let { Text(it, color = cores.error, style = MaterialTheme.typography.bodyMedium) }
        }
    }
    if (escolhendo) {
        val escolher = { mes: Int ->
            falhou = definirAbertura(mes)
            escolhendo = false
        }
        AlertDialog(
            onDismissRequest = { escolhendo = false },
            title = { Text(stringResource(R.string.mei_qual_mes, l.ano)) },
            text = {
                Column(Modifier.verticalScroll(rememberScrollState())) {
                    BotaoDeTexto(onClick = { escolher(0) }) { Text(stringResource(R.string.mei_nao_abriu)) }
                    meses.forEachIndexed { i, nome -> BotaoDeTexto(onClick = { escolher(i + 1) }) { Text(nome) } }
                }
            },
            confirmButton = {
                BotaoDeTexto(onClick = { escolhendo = false }) { Text(stringResource(R.string.cancelar)) }
            },
        )
    }
}

@Composable
internal fun Aviso(texto: String, erro: Boolean) {
    Card(
        colors = CardDefaults.cardColors(
            containerColor = if (erro) MaterialTheme.colorScheme.errorContainer else MaterialTheme.colorScheme.secondaryContainer,
        ),
        modifier = Modifier.fillMaxWidth(),
    ) {
        Text(texto, modifier = Modifier.padding(14.dp))
    }
}

@Composable
internal fun Campo(
    valor: String,
    mudar: (String) -> Unit,
    rotulo: String,
    ajuda: String? = null,
    numerico: Boolean = false,
    erro: Boolean = false,
    habilitado: Boolean = true,
    mascara: VisualTransformation = VisualTransformation.None,
    teclado: KeyboardType = if (numerico) KeyboardType.Number else KeyboardType.Text,
) {
    OutlinedTextField(
        value = valor,
        onValueChange = mudar,
        enabled = habilitado,
        label = { Text(rotulo) },
        supportingText = ajuda?.let { { Text(it) } },
        isError = erro,
        singleLine = true,
        visualTransformation = mascara,
        keyboardOptions = KeyboardOptions(keyboardType = teclado),
        modifier = Modifier.fillMaxWidth(),
    )
}

@Composable
private fun TelaEmpresa(motor: Motor, voltar: () -> Unit) {
    val lida = remember { runCatching { motor.empresa() } }
    // a leitura que falhou abre o formulario vazio COM o motivo (abaixo), e nao como se nada estivesse configurado
    val atual = lida.getOrElse {
        Empresa("", "", "", "", 2u, 0u, Tributos("", "", "", ""), "", false, "1", 1uL)
    }
    var cnpj by rememberSaveable { mutableStateOf(atual.cnpj) }
    var nome by rememberSaveable { mutableStateOf(atual.nome) }
    var municipio by rememberSaveable { mutableStateOf(atual.municipio) }
    var im by rememberSaveable { mutableStateOf(atual.inscricaoMunicipal) }
    var regime by rememberSaveable { mutableIntStateOf(atual.opSimples.toInt()) }
    var apuracao by rememberSaveable { mutableIntStateOf(atual.regimeApuracao.toInt()) }
    var tribSimples by rememberSaveable { mutableStateOf(atual.tributos.simples) }
    var tribFederal by rememberSaveable { mutableStateOf(atual.tributos.federal) }
    var tribEstadual by rememberSaveable { mutableStateOf(atual.tributos.estadual) }
    var tribMunicipal by rememberSaveable { mutableStateOf(atual.tributos.municipal) }
    var aliquotaIss by rememberSaveable { mutableStateOf(atual.aliquotaIss) }
    var producao by rememberSaveable { mutableStateOf(atual.producao) }
    var serie by rememberSaveable { mutableStateOf(atual.serie) }
    var proximo by rememberSaveable { mutableStateOf(atual.proximoNumero.toString()) }
    // o numero que a tela pos no campo: diferente dele, foi a pessoa que digitou
    var proximoLido by rememberSaveable { mutableStateOf(atual.proximoNumero.toString()) }
    var confirmarProducao by remember { mutableStateOf(false) }
    val mudou = listOf<Any>(
        cnpj, nome, municipio, im, regime, apuracao, tribSimples, tribFederal, tribEstadual, tribMunicipal, aliquotaIss, producao, serie,
    ) != listOf<Any>(
        atual.cnpj, atual.nome, atual.municipio, atual.inscricaoMunicipal, atual.opSimples.toInt(), atual.regimeApuracao.toInt(),
        atual.tributos.simples, atual.tributos.federal, atual.tributos.estadual, atual.tributos.municipal, atual.aliquotaIss,
        atual.producao, atual.serie,
    ) || proximo != proximoLido
    SegurarOAviso(mudou)
    var procurandoMunicipio by remember { mutableStateOf(false) }

    val falhaGenerica = stringResource(R.string.falha_generica)
    var falhaTexto by remember { mutableStateOf(lida.exceptionOrNull()?.let { mensagem(it, falhaGenerica) }) }

    /** Cada empresa, ambiente e serie tem a sua numeracao: ao trocar, a tela mostra a de la'. O numero do teste ia para a producao. */
    fun relerNumero() {
        runCatching { motor.proximoNumeroEm(if (cnpjValido(cnpj)) cnpj else "", producao, serie) }
            .onSuccess { proximo = it.toString() }
            // vazio nao salva: o numero que estava na tela e' da outra empresa, do outro ambiente ou da outra serie
            .onFailure { proximo = ""; falhaTexto = mensagem(it, falhaGenerica) }
        proximoLido = proximo
    }
    fun irParaTeste() {
        if (!producao) return
        producao = false
        relerNumero()
    }
    val cnpjOk = cnpj.length == 14 && cnpjValido(cnpj)
    Campo(
        cnpj,
        {
            val novo = Mascaras.limparDocumento(it)
            val outro = novo != cnpj
            cnpj = novo
            // a outra empresa segue a numeracao dela; na primeira vez so' ha uma, e o numero digitado fica
            if (outro && atual.cnpj.isNotEmpty() && novo.length == 14 && cnpjValido(novo)) {
                val daPessoa = proximo.takeIf { it != proximoLido }?.toULongOrNull()
                val lidoAntes = proximoLido
                relerNumero()
                // o que a pessoa digitou antes de corrigir o CNPJ continua, se nao for para tras. A empresa que ja' tem a numeracao
                // dela neste aparelho fica com a dela: o numero nao volta
                val lido = proximoLido.toULongOrNull()
                val semNumeracaoPropria = proximoLido == lidoAntes || lido == 1uL
                if (daPessoa != null && lido != null && daPessoa > lido && semNumeracaoPropria) proximo = daPessoa.toString()
            }
        },
        stringResource(R.string.cnpj),
        stringResource(if (cnpj.length == 14 && !cnpjOk) R.string.cnpj_errado else R.string.cnpj_ajuda),
        erro = cnpj.length == 14 && !cnpjOk, mascara = Mascara.DOCUMENTO,
    )
    Campo(nome, { nome = it.take(150) }, stringResource(R.string.razao_social))
    // com os 7 digitos, o nome da cidade aparece embaixo do codigo (confere o que foi digitado)
    val achado = remember(municipio) { if (municipio.length == 7) municipioDoCodigo(municipio) else null }
    Campo(
        municipio, { municipio = it.filter(Char::isDigit).take(7) }, stringResource(R.string.municipio),
        when {
            achado != null -> stringResource(R.string.municipio_achado, achado.nome, achado.uf)
            municipio.length == 7 -> stringResource(R.string.municipio_nao_consta)
            else -> stringResource(R.string.municipio_ajuda)
        },
        numerico = true, erro = municipio.length == 7 && achado == null,
    )
    BotaoContornado(onClick = { procurandoMunicipio = true }, modifier = Modifier.fillMaxWidth()) {
        Text(stringResource(R.string.municipio_procurar))
    }
    if (procurandoMunicipio) {
        EscolherSalvo(
            titulo = stringResource(R.string.municipio_procurar),
            buscar = { procurarMunicipios(it) },
            chave = { it.codigo },
            linha1 = { stringResource(R.string.municipio_achado, it.nome, it.uf) },
            linha2 = { stringResource(R.string.municipio_linha_codigo, it.codigo) },
            escolher = { m ->
                municipio = m.codigo
                procurandoMunicipio = false
            },
            fechar = { procurandoMunicipio = false },
            dica = stringResource(R.string.municipio_busca_dica),
        )
    }
    Campo(im, { im = it.take(15) }, stringResource(R.string.inscricao_municipal), stringResource(R.string.inscricao_municipal_ajuda))
    Text(stringResource(R.string.regime), style = MaterialTheme.typography.titleSmall)
    listOf(2 to R.string.regime_mei, 3 to R.string.regime_simples, 1 to R.string.regime_nao_optante).forEach { (codigo, rotulo) ->
        Row(
            Modifier
                .fillMaxWidth()
                .selectable(selected = regime == codigo, onClick = { regime = codigo }),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            RadioButton(selected = regime == codigo, onClick = { regime = codigo })
            Text(stringResource(rotulo))
        }
    }
    if (regime == 3) {
        Text(stringResource(R.string.apuracao), style = MaterialTheme.typography.titleSmall)
        listOf(1 to R.string.apuracao_1, 2 to R.string.apuracao_2, 3 to R.string.apuracao_3).forEach { (codigo, rotulo) ->
            Row(
                Modifier
                    .fillMaxWidth()
                    .selectable(selected = apuracao == codigo, onClick = { apuracao = codigo }),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                RadioButton(selected = apuracao == codigo, onClick = { apuracao = codigo })
                Text(stringResource(rotulo))
            }
        }
    }
    if (regime != 2) {
        Text(stringResource(R.string.tributos), style = MaterialTheme.typography.titleSmall)
        Text(stringResource(R.string.tributos_explica), style = MaterialTheme.typography.bodySmall)
        if (regime == 3) {
            CampoPercentual(tribSimples, { tribSimples = it }, R.string.tributos_simples)
        } else {
            CampoPercentual(tribFederal, { tribFederal = it }, R.string.tributos_federal)
            CampoPercentual(tribEstadual, { tribEstadual = it }, R.string.tributos_estadual)
            CampoPercentual(tribMunicipal, { tribMunicipal = it }, R.string.tributos_municipal)
        }
        CampoPercentual(
            aliquotaIss, { aliquotaIss = it }, R.string.aliquota_iss,
            if (regime == 3) R.string.aliquota_iss_ajuda_simples else R.string.aliquota_iss_ajuda,
        )
    }
    Text(stringResource(R.string.ambiente), style = MaterialTheme.typography.titleSmall)
    Row(Modifier.selectable(selected = !producao, onClick = { irParaTeste() }), verticalAlignment = Alignment.CenterVertically) {
        RadioButton(selected = !producao, onClick = { irParaTeste() })
        Text(stringResource(R.string.ambiente_opcao_teste))
    }
    Row(Modifier.selectable(selected = producao, onClick = { confirmarProducao = true }), verticalAlignment = Alignment.CenterVertically) {
        RadioButton(selected = producao, onClick = { confirmarProducao = true })
        Text(stringResource(R.string.ambiente_opcao_producao))
    }
    if (confirmarProducao) {
        AlertDialog(
            onDismissRequest = { confirmarProducao = false },
            title = { Text(stringResource(R.string.producao_confirmar_titulo)) },
            text = { Text(stringResource(R.string.producao_confirmar_texto)) },
            confirmButton = {
                BotaoDeTexto(onClick = { producao = true; confirmarProducao = false; relerNumero() }) {
                    Text(stringResource(R.string.producao_confirmar_sim))
                }
            },
            dismissButton = {
                BotaoDeTexto(onClick = { confirmarProducao = false }) { Text(stringResource(R.string.producao_confirmar_nao)) }
            },
        )
    }
    Text(stringResource(R.string.numeracao), style = MaterialTheme.typography.titleSmall)
    Campo(serie, { serie = it.filter(Char::isDigit).take(5); relerNumero() }, stringResource(R.string.serie), stringResource(R.string.serie_ajuda), numerico = true)
    Campo(
        proximo, { proximo = it.filter(Char::isDigit).take(15) }, stringResource(R.string.proximo_numero),
        stringResource(R.string.proximo_numero_ajuda),
        numerico = true,
    )
    falhaTexto?.let { Aviso(it, true) }
    Button(
        onClick = {
            falhaTexto = try {
                motor.salvarEmpresa(
                    // o campo vazio nao salva (o botao fica desligado): antes virava o numero 1, calado
                    Empresa(
                        cnpj, nome, im, municipio, regime.toUByte(), apuracao.toUByte(),
                        Tributos(tribSimples, tribFederal, tribEstadual, tribMunicipal), aliquotaIss, producao, serie,
                        proximo.toULong(),
                    ),
                )
                voltar()
                null
            } catch (e: Exception) {
                mensagem(e, falhaGenerica)
            }
        },
        enabled = cnpjOk && nome.isNotBlank() && municipio.length == 7 && proximo.toULongOrNull() != null,
        modifier = Modifier.fillMaxWidth(),
    ) { Text(stringResource(R.string.salvar)) }
}

@Composable
private fun CampoPercentual(valor: String, mudar: (String) -> Unit, @StringRes rotulo: Int, @StringRes ajuda: Int? = null) {
    Campo(
        valor, { mudar(Mascaras.limparValor(it).take(6)) }, stringResource(rotulo), ajuda?.let { stringResource(it) },
        teclado = KeyboardType.Decimal,
    )
}

/**
 * Pede a senha do certificado na hora de usa-la, para quem nao a guardou. Ela fica so' nesta janela: nao vai para o cofre
 * nem para o estado que o Android guarda da tela.
 */
@Composable
private fun PedirSenha(fechar: () -> Unit, usar: (String) -> Unit) {
    var senha by remember { mutableStateOf("") }
    AlertDialog(
        onDismissRequest = fechar,
        // a senha nao sai em captura, gravacao de tela nem na lista de apps recentes
        properties = DialogProperties(securePolicy = SecureFlagPolicy.SecureOn),
        title = { Text(stringResource(R.string.certificado_senha)) },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                Text(stringResource(R.string.senha_na_hora))
                CampoSenha(senha) { senha = it }
            }
        },
        confirmButton = {
            BotaoDeTexto(enabled = senha.isNotEmpty(), onClick = { fechar(); usar(senha) }) {
                Text(stringResource(R.string.continuar))
            }
        },
        dismissButton = { BotaoDeTexto(onClick = fechar) { Text(stringResource(R.string.cancelar)) } },
    )
}

@Composable
private fun CampoSenha(senha: String, mudar: (String) -> Unit) {
    OutlinedTextField(
        value = senha,
        onValueChange = mudar,
        label = { Text(stringResource(R.string.certificado_senha)) },
        singleLine = true,
        visualTransformation = PasswordVisualTransformation(),
        keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Password),
        modifier = Modifier.fillMaxWidth(),
    )
}

/** Enquanto a tela esta aberta, ela nao sai em captura, gravacao de tela nem na lista de apps recentes. */
@Composable
private fun TelaProtegida() {
    val janela = (LocalContext.current as? android.app.Activity)?.window ?: return
    DisposableEffect(janela) {
        janela.addFlags(WindowManager.LayoutParams.FLAG_SECURE)
        onDispose { janela.clearFlags(WindowManager.LayoutParams.FLAG_SECURE) }
    }
}

@Composable
private fun TelaCertificado(motor: Motor, senhas: Senhas) {
    TelaProtegida()
    val contexto = LocalContext.current
    val escopo = rememberCoroutineScope()
    // escolher o arquivo ja' poe o app em segundo plano: a escolha feita volta
    var arquivo by rememberSaveable { mutableStateOf<Uri?>(null) }
    // a senha NUNCA vai para o estado guardado da tela: se o app for encerrado, digita-se de novo
    var senha by remember { mutableStateOf("") }
    var guardar by rememberSaveable { mutableStateOf(true) }
    var resumo by remember { mutableStateOf<ResumoCertificado?>(null) }
    var falhaTexto by remember { mutableStateOf<String?>(null) }
    var conexao by remember { mutableStateOf<Pair<String, Boolean>?>(null) }
    var ocupado by remember { mutableStateOf(false) }
    val escolher = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
        if (uri != null) arquivo = uri
    }

    val falhaGenerica = stringResource(R.string.falha_generica)
    val senhaNaoGuardada = stringResource(R.string.certificado_senha_nao_guardada)
    val donoFalhou = stringResource(R.string.dono_falhou)
    val donoDesistiu = stringResource(R.string.dono_desistiu)
    val nadaMudou = stringResource(R.string.dono_nada_mudou)
    var perdida by remember { mutableStateOf(senhas.perdida) }
    var pedindoSenha by remember { mutableStateOf(false) }
    var temSenha by remember { mutableStateOf(senhas.tem()) }
    var removendo by remember { mutableStateOf(false) }
    fun testar(s: String) {
        ocupado = true
        conexao = null
        escopo.launch {
            val r = withContext(Dispatchers.IO) { runCatching { motor.testarConexao(s) } }
            conexao = r.fold({ it to true }, { mensagem(it, falhaGenerica) to false })
            ocupado = false
        }
    }
    if (pedindoSenha) PedirSenha({ pedindoSenha = false }) { testar(it) }
    val comDono = lembrarDono()
    var pedeDono by remember { mutableStateOf(senhas.pedeDono) }

    /** Liga ou desliga a identificacao do titular do aparelho: nos dois casos ele se identifica, e a senha se cifra de novo. */
    fun trocarDono(ligar: Boolean) = comDono({ falhaTexto = nadaMudou }) {
        ocupado = true
        falhaTexto = null
        escopo.launch {
            val r = withContext(Dispatchers.IO) {
                runCatching {
                    val s = senhas.ler() ?: error("sem senha")
                    if (ligar) motor.certificado(s).let { senhas.guardarComDono(s, it.validoAte, conferidoPara(motor, it)) } else senhas.guardar(s)
                }
            }
            r.onFailure { falhaTexto = (it as? ErroMotor.Falha)?.mensagem ?: donoFalhou }
            pedeDono = senhas.pedeDono
            temSenha = senhas.tem()
            ocupado = false
        }
    }
    LaunchedResumo(motor, senhas) { resumo = it }

    Text(stringResource(R.string.certificado_explicacao), style = MaterialTheme.typography.bodyMedium)
    resumo?.let { r ->
        Aviso(
            // a frase ja traz titular, documento mascarado e validade
            buildString {
                append(r.frase)
                r.avisos.forEach { append("\n- $it") }
            },
            !r.ok,
        )
    }
    BotaoContornado(onClick = { escolher.launch(arrayOf("*/*")) }, modifier = Modifier.fillMaxWidth()) {
        Text(stringResource(if (arquivo == null) R.string.certificado_escolher else R.string.certificado_trocar))
    }
    if (arquivo == null) {
        Text(
            stringResource(R.string.certificado_dica_toque),
            style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
    }
    CampoSenha(senha) { senha = it }
    Row(
        Modifier
            .fillMaxWidth()
            .selectable(selected = guardar, onClick = { guardar = !guardar }),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Checkbox(checked = guardar, onCheckedChange = { guardar = it })
        Text(stringResource(R.string.certificado_guardar_senha))
    }
    if (perdida) Aviso(stringResource(R.string.dono_perdida), true)
    falhaTexto?.let { Aviso(it, true) }
    Button(
        enabled = !ocupado && senha.isNotEmpty() && (arquivo != null || motor.temCertificado()),
        onClick = {
            ocupado = true
            falhaTexto = null
            escopo.launch {
                val uri = arquivo
                val r = withContext(Dispatchers.IO) {
                    runCatching {
                        if (uri != null) {
                            val bytes = contexto.contentResolver.openInputStream(uri)?.use { it.readBytes() }
                                ?: throw IllegalStateException()
                            motor.importarCertificado(bytes, senha)
                        } else {
                            motor.certificado(senha)
                        }
                    }
                }
                r.onSuccess {
                    resumo = it
                    arquivo = null
                    // o Keystore que falha (aparelho sem trava de tela, chave invalidada) nao derruba o app: o certificado
                    // ja' esta importado, so' a senha fica sem guardar
                    val digitada = senha
                    // sem a trava de tela nao ha' como pedir: a senha se guarda sem isso, e a opcao aparece desligada
                    if (guardar && senhas.querDono && temTravaDeTela(contexto)) {
                        // quem pede o titular do aparelho segue pedindo com o certificado novo; se ele desiste aqui, a senha do
                        // certificado de antes nao fica no lugar da nova: sem nenhuma, o app a pede na hora de emitir
                        if (uri != null) senhas.apagarSoASenha()
                        comDono({ falhaTexto = if (uri != null) senhaNaoGuardada else nadaMudou }) {
                            runCatching { senhas.guardarComDono(digitada, it.validoAte, conferidoPara(motor, it)) }
                                .onFailure { falhaTexto = senhaNaoGuardada }
                            pedeDono = senhas.pedeDono
                            temSenha = senhas.tem()
                            perdida = senhas.perdida
                        }
                    } else {
                        runCatching { if (guardar) senhas.guardar(digitada) else senhas.apagar() }
                            .onFailure { falhaTexto = senhaNaoGuardada }
                    }
                    pedeDono = senhas.pedeDono
                    temSenha = senhas.tem()
                    perdida = senhas.perdida
                    senha = ""
                }.onFailure { falhaTexto = mensagem(it, falhaGenerica) }
                ocupado = false
            }
        },
        modifier = Modifier.fillMaxWidth(),
    ) { Text(stringResource(if (arquivo != null) R.string.certificado_importar else R.string.certificado_conferir)) }

    if (motor.temCertificado()) {
        if (temSenha) {
            val podeLigar = pedeDono || temTravaDeTela(contexto)
            Row(
                Modifier
                    .fillMaxWidth()
                    .toggleable(pedeDono, enabled = !ocupado && podeLigar, role = Role.Switch) { trocarDono(it) },
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                Column(Modifier.weight(1f)) {
                    Text(stringResource(R.string.dono_pedir))
                    Text(
                        stringResource(if (podeLigar) R.string.dono_pedir_ajuda else R.string.dono_sem_trava),
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
                Switch(checked = pedeDono, onCheckedChange = null, enabled = !ocupado && podeLigar)
            }
        }
        BotaoContornado(
            enabled = !ocupado,
            onClick = {
                fun ja() = senhas.ler().let { if (it == null) pedindoSenha = true else testar(it) }
                conexao = null
                if (senhas.pedeDono) comDono({ conexao = donoDesistiu to false }) { ja() } else ja()
            },
            modifier = Modifier.fillMaxWidth(),
        ) { Text(stringResource(R.string.certificado_testar)) }
        conexao?.let { (texto, ok) -> Aviso(texto, !ok) }
        BotaoDeTexto(enabled = !ocupado, onClick = { removendo = true }, modifier = Modifier.fillMaxWidth()) {
            Text(stringResource(R.string.certificado_remover), color = MaterialTheme.colorScheme.error)
        }
    }
    if (removendo) {
        AlertDialog(
            onDismissRequest = { removendo = false },
            title = { Text(stringResource(R.string.certificado_remover_titulo)) },
            text = { Text(stringResource(R.string.certificado_remover_texto)) },
            confirmButton = {
                BotaoDeTexto(onClick = {
                    removendo = false
                    runCatching {
                        motor.removerCertificado()
                        senhas.apagar()
                    }
                        .onSuccess { resumo = null; conexao = null; falhaTexto = null; temSenha = false; pedeDono = false; perdida = false }
                        .onFailure { falhaTexto = mensagem(it, falhaGenerica) }
                }) { Text(stringResource(R.string.certificado_remover), color = MaterialTheme.colorScheme.error) }
            },
            dismissButton = { BotaoDeTexto(onClick = { removendo = false }) { Text(stringResource(R.string.cancelar)) } },
        )
    }
    if (ocupado) CircularProgressIndicator()
}

/** O CNPJ da empresa cadastrada, se o certificado lhe serve; vazio se nao: o passo 2 do Inicio pede para conferir. */
private fun conferidoPara(motor: Motor, r: ResumoCertificado): String = if (r.ok) motor.empresa().cnpj else ""

/** Mostra o certificado ja importado, com a senha guardada, ao abrir a tela. */
@Composable
private fun LaunchedResumo(motor: Motor, senhas: Senhas, mostrar: (ResumoCertificado) -> Unit) {
    androidx.compose.runtime.LaunchedEffect(Unit) {
        val s = senhas.lerSemPedir() ?: return@LaunchedEffect
        if (!motor.temCertificado()) return@LaunchedEffect
        withContext(Dispatchers.IO) { runCatching { motor.certificado(s) } }.onSuccess(mostrar)
    }
}

@Composable
/**
 * `base`: a nota cujos dados preenchem o formulario; com `substituir`, a nota nova a substitui. `mensal`: a nota de
 * todo mes que preenche o formulario; autorizada a nota, ela fica feita no mes. `abertura` muda a cada pedido de
 * abrir a tela: o formulario se preenche uma vez por abertura, e o que o usuario mudou depois volta com o app.
 */
private fun TelaEmitir(
    motor: Motor,
    senhas: Senhas,
    guardaDaMensal: Saver<NotaMensal?, ArrayList<String>>,
    abertura: Int,
    base: NotaBase?,
    substituir: Boolean,
    mensal: NotaMensal?,
) {
    val contexto = LocalContext.current
    val escopo = rememberCoroutineScope()
    var documento by rememberSaveable { mutableStateOf("") }
    var nome by rememberSaveable { mutableStateOf("") }
    var codigo by rememberSaveable { mutableStateOf("") }
    var descricao by rememberSaveable { mutableStateOf("") }
    var valor by rememberSaveable { mutableStateOf("") }
    var issRetido by rememberSaveable { mutableStateOf(false) }
    var salvar by rememberSaveable { mutableStateOf(true) }
    var ocupado by emitindo
    // um pedido estava no ar quando o app foi para o segundo plano: se ele voltar encerrado, ninguem viu o desfecho
    var enviando by rememberSaveable { mutableStateOf(notaNoAr) }
    var resultado by rememberSaveable(stateSaver = Desfecho.guarda) { mutableStateOf(null) }
    var confirmar by remember { mutableStateOf(false) }
    var confirmarDesistir by remember { mutableStateOf(false) }
    // a nota sem confirmacao da Receita: enquanto existir, o formulario fica congelado com os dados dela
    // (a que esta' no ar aparece no fim do envio, se ficar sem resposta)
    var pendente by remember { mutableStateOf(if (notaNoAr) null else runCatching { motor.pendente() }.getOrNull()) }
    // o arquivo da pendente nao se le: sem o formulario dela, mas com a saida (desistir)
    var pendenteRuim by remember { mutableStateOf(if (notaNoAr) null else runCatching { motor.pendente() }.exceptionOrNull()) }
    // uma nota igual a esta ja' emitida: a confirmacao avisa
    var notaIgual by remember { mutableStateOf<String?>(null) }
    // muda a cada gravacao ou exclusao de cadastro: os botoes "salvos" releem a contagem
    var versaoSalvos by remember { mutableIntStateOf(0) }
    var escolhendoCliente by remember { mutableStateOf(false) }
    var escolhendoServico by remember { mutableStateOf(false) }
    var procurandoCodigo by remember { mutableStateOf(false) }
    // a nota que esta emissao substitui; sai depois que a substituta e' autorizada
    var substituta by rememberSaveable(stateSaver = NotaBase.guarda) { mutableStateOf(base.takeIf { substituir }) }
    var motivoSubst by rememberSaveable { mutableStateOf("99") }
    val mei = remember { runCatching { motor.empresa().opSimples.toInt() == 2 }.getOrDefault(false) }
    var textoSubst by rememberSaveable { mutableStateOf("") }
    val producao = remember { runCatching { motor.empresa().producao }.getOrDefault(false) }
    val primeiraDoAparelho = remember(versaoSalvos) {
        runCatching { motor.empresa().let { it.producao && it.proximoNumero == 1uL } && motor.notasEmitidas().isEmpty() }
            // CALADO-OK: sem ler a pasta, so' nao aparece o lembrete da numeracao; a propria emissao diz o erro da pasta
            .getOrDefault(false)
    }
    val temClientes = remember(versaoSalvos) { runCatching { motor.clientes("").isNotEmpty() }.getOrDefault(false) }
    val temServicos = remember(versaoSalvos) { runCatching { motor.servicos("").isNotEmpty() }.getOrDefault(false) }
    val generico = stringResource(R.string.falha_generica)

    // o formulario mostra o pedido congelado
    androidx.compose.runtime.LaunchedEffect(pendente) {
        pendente?.pedido?.let { p ->
            documento = p.tomadorDocumento
            nome = p.tomadorNome
            codigo = p.codigoServico
            descricao = p.descricao
            valor = Mascaras.limparValor(p.valor)
            issRetido = p.issRetido
        }
    }
    val interrompido = stringResource(R.string.emitir_interrompido)
    // a nota de todo mes ainda nao feita; sai depois da nota autorizada
    var daMensal by rememberSaveable(stateSaver = guardaDaMensal) { mutableStateOf(mensal) }
    // a abertura que ja preencheu o formulario: na volta do app encerrado ele fica como o usuario deixou
    var preenchida by rememberSaveable { mutableIntStateOf(-1) }
    // a tela abriu com uma pendente de antes: quem desiste dela volta ao que veio fazer (`refazer` preenche de novo)
    var pendenteDeAntes by rememberSaveable { mutableStateOf(false) }
    var refazer by remember { mutableIntStateOf(0) }
    // a nota nova comeca com os dados da nota mensal ou da nota base (sem pendente: a pendente manda no formulario)
    androidx.compose.runtime.LaunchedEffect(abertura, refazer) {
        if (preenchida == abertura) return@LaunchedEffect
        val deAntes = pendente ?: if (notaNoAr) withContext(Dispatchers.IO) { runCatching { motor.pendente() }.getOrNull() } else null
        deAntes?.let { p ->
            // a tela abriu com uma pendente: autorizada, ela marca como feita a mensal que ela e', nao a que se abriu, e
            // nao conclui esta substituicao. A que nasceu nesta tela segue ligada com a mensal e a substituicao dela
            if (preenchida < 0) {
                val lidas = withContext(Dispatchers.IO) { runCatching { motor.mensais() } }
                // sem a lista a pendente pode ser de uma mensal que nao vai ficar marcada: diga
                lidas.onFailure { resultado = Desfecho(mensagem(it, generico), false) }
                daMensal = mensalDoPedido(lidas.getOrDefault(listOfNotNull(mensal)), p.pedido, p.emissao)
                substituta = null
            }
            pendenteDeAntes = true
            preenchida = abertura
            return@LaunchedEffect
        }
        daMensal = mensal
        substituta = base.takeIf { substituir }
        // o aviso do envio interrompido fica ate' a proxima emissao: e' ele que evita a nota em dobro
        if (resultado?.texto != interrompido) resultado = null
        if (mensal != null) {
            documento = mensal.tomadorDocumento
            nome = mensal.tomadorNome
            codigo = mensal.codigoServico
            descricao = mensal.descricao
            valor = Mascaras.limparValor(mensal.valor)
            issRetido = mensal.issRetido == true && !mei
        } else if (base != null) {
            // vazio ate' ler a nota: se a leitura falha, os dados de outra nota nao podem ficar no lugar dos dela
            documento = ""
            nome = ""
            codigo = ""
            descricao = ""
            valor = ""
            issRetido = false
            withContext(Dispatchers.IO) { runCatching { motor.pedidoDaNota(base.chave) } }.onFailure {
                resultado = Desfecho(mensagem(it, generico), false)
            }.onSuccess { p ->
                documento = p.tomadorDocumento
                nome = p.tomadorNome
                codigo = p.codigoServico
                descricao = p.descricao
                valor = Mascaras.limparValor(p.valor)
                issRetido = p.issRetido
            }
        }
        preenchida = abertura
    }
    // o fim do envio, visto pela tela viva: a que enviou, a recriada no meio dele ou a que voltou com o app encerrado.
    // Nesta ultima ninguem viu a resposta: sem pendente a nota pode ter saido, e o formulario voltou cheio
    androidx.compose.runtime.LaunchedEffect(ocupado, enviosTerminados.intValue) {
        if (enviando && !ocupado) {
            withContext(Dispatchers.IO) { runCatching { motor.pendente() } }.let {
                pendente = it.getOrNull()
                pendenteRuim = it.exceptionOrNull()
            }
            enviando = false
            val desfecho = desfechoDoEnvio
            if (desfecho != null) {
                resultado = desfecho
                if (desfecho.ok) {
                    // o envio da tela anterior ja' concluiu a substituicao e marcou a mensal
                    substituta = null
                    daMensal = null
                    pendenteDeAntes = false
                }
            } else if (pendente == null) {
                resultado = Desfecho(interrompido, false)
            }
        }
    }
    val livre = pendente == null && !ocupado
    // o que a nota mensal ou a nota base preencheu volta com um toque; o que a pessoa escreveu, nao
    var veioPronto by rememberSaveable { mutableStateOf("") }
    val noFormulario = listOf(documento, nome, codigo, descricao, valor).joinToString("\u0000")
    val comoEsta = "$noFormulario\u0000$issRetido\u0000$motivoSubst\u0000$textoSubst"
    // uma vez por preenchimento: na volta do app encerrado o efeito roda de novo, e o digitado viraria "veio pronto"
    var prontoDe by rememberSaveable { mutableIntStateOf(Int.MIN_VALUE) }
    androidx.compose.runtime.LaunchedEffect(preenchida) {
        if (prontoDe != preenchida) {
            prontoDe = preenchida
            veioPronto = comoEsta
        }
    }
    // a nota que saiu deixa o formulario cheio com o que ja' foi enviado; o que se digita depois dela e' outra nota
    var enviadaChave by rememberSaveable { mutableStateOf("") }
    androidx.compose.runtime.LaunchedEffect(resultado) {
        val chave = resultado?.takeIf { it.ok }?.chave ?: return@LaunchedEffect
        if (chave != enviadaChave) {
            enviadaChave = chave
            veioPronto = comoEsta
        }
    }
    // a autorizada agora ainda nao virou "veio pronto" (o efeito acima roda depois): sem isto o aviso de uma nota mensal que
    // esperava abria por cima do resultado
    val saiuAgora = resultado?.let { it.ok && it.chave != enviadaChave } == true
    val porEnviar = livre && !enviando && !saiuAgora && noFormulario.any { it != '\u0000' } && comoEsta != veioPronto
    SegurarOAviso(porEnviar)

    // o envio que espera a senha do certificado (de quem nao a guardou neste aparelho)
    var esperaSenha by remember { mutableStateOf<((String) -> Unit)?>(null) }
    val comDono = lembrarDono()
    val semDono = stringResource(R.string.dono_desistiu)

    /**
     * Envia (nova ou de novo) e mostra o desfecho; a nota autorizada salva o cliente e o servico se pedido. `digitada`: a
     * senha do certificado, quando ela nao esta guardada.
     */
    fun enviar(pedido: PedidoServico, digitada: String? = null, chamada: (String) -> uniffi.rustnf_ffi.Emissao) {
        // o segundo toque (no mesmo quadro, antes de a tela redesenhar o botao desligado) nao envia de novo
        if (ocupado) return
        if (digitada == null && senhas.pedeDono) {
            comDono({ resultado = Desfecho(semDono, false) }) {
                senhas.ler().let { if (it == null) esperaSenha = { d -> enviar(pedido, d, chamada) } else enviar(pedido, it, chamada) }
            }
            return
        }
        val s = digitada ?: senhas.ler()
        if (s == null) {
            esperaSenha = { enviar(pedido, it, chamada) }
            return
        }
        ocupado = true
        notaNoAr = true
        enviando = true
        resultado = null
        desfechoDoEnvio = null
        val guardar = salvar
        val reenviada = pendente
        // comeca ja' (UNDISPATCHED) e vai ate' o fim (NonCancellable): a tela recriada no meio nao pode perder o que vem
        // depois do envio (a nota sai do mesmo jeito, e a mensal ficaria por fazer) nem deixar `ocupado` preso
        escopo.launch(start = CoroutineStart.UNDISPATCHED) {
            withContext(NonCancellable) {
                val r = withContext(Dispatchers.IO) { runCatching { chamada(s) } }
                // so' a nota autorizada salva: o cliente recusado pela Receita nao entra na lista
                val avisoSalvar = if (r.isSuccess && guardar) {
                    withContext(Dispatchers.IO) { salvarDoPedido(motor, pedido, generico) }
                } else {
                    null
                }
                // a que ja existia e pode ter sido cancelada nao da' o mes por feito: quem diz e' a nota guardada na pasta
                val conferida = r.getOrNull()?.situacao != "nao_conferida"
                // a nota de todo mes fica feita neste mes (a nota ja saiu: a falha aqui so' deixa o lembrete de pe); a
                // pendente do mes passado, reenviada depois da virada, nao marca a do mes novo
                val avisoMensal = daMensal?.takeIf { r.isSuccess && eDaMensal(it, pedido.tomadorDocumento, pedido.tomadorNome) }?.let { m ->
                    withContext(Dispatchers.IO) {
                        runCatching {
                            val deste = conferida && (
                                reenviada == null || motor.mensais().any {
                                    it.apelido == m.apelido && reenviada.emissao.startsWith(it.mes)
                                }
                                )
                            if (deste) motor.marcarMensalFeita(m.apelido, r.getOrThrow().chave)
                            deste
                        }
                    }
                        .onSuccess { marcada -> if (marcada) Lembrete.tirar(contexto, m.apelido); daMensal = null }
                        .exceptionOrNull()?.let { mensagem(it, generico) }
                }
                resultado = r.fold(
                    { e ->
                        Desfecho(
                            buildString {
                                append(contexto.getString(if (conferida) R.string.nota_autorizada else R.string.nota_nao_conferida))
                                if (e.numero.isNotEmpty()) append("\n" + contexto.getString(R.string.nota_numero, e.numero))
                                append("\n" + contexto.getString(R.string.nota_chave, e.chave))
                                if (e.resumo.isNotBlank()) append("\n${e.resumo}")
                                when {
                                    avisoSalvar == null -> {}
                                    avisoSalvar.isEmpty() -> append("\n\n" + contexto.getString(R.string.salvos_ok))
                                    else -> append("\n\n" + contexto.getString(R.string.salvos_falha, avisoSalvar))
                                }
                                avisoMensal?.let { append("\n\n" + contexto.getString(R.string.mensal_marcar_falhou, it)) }
                            },
                            true, e.chave, e.numero,
                        )
                    },
                    { Desfecho(mensagem(it, generico), false) },
                )
                desfechoDoEnvio = resultado
                withContext(Dispatchers.IO) { runCatching { motor.pendente() } }.let {
                    pendente = it.getOrNull()
                    pendenteRuim = it.exceptionOrNull()
                }
                // autorizada a substituta, a proxima emissao desta tela e' uma nota comum
                if (r.isSuccess) {
                    substituta = null
                    pendenteDeAntes = false
                }
                versaoSalvos++
                // `enviando` quem apaga e' a tela viva (o efeito acima): na recriacao dentro do mesmo processo o estado
                // guardado e' o MESMO objeto, e apaga-lo aqui tirava o desfecho da tela nova
                notaNoAr = false
                ocupado = false
                enviosTerminados.intValue++
            }
        }
    }

    esperaSenha?.let { usar -> PedirSenha({ esperaSenha = null }, usar) }
    Aviso(stringResource(if (producao) R.string.emitir_aviso_producao else R.string.emitir_aviso_teste), producao)
    daMensal?.takeIf { pendente == null && eDaMensal(it, documento, nome) }?.let { m ->
        Aviso(
            if (m.valor.isEmpty()) {
                stringResource(R.string.mensal_emitindo_sem_valor, m.tomadorNome.ifBlank { m.apelido }, mesParaTela(m.mes))
            } else {
                stringResource(R.string.mensal_emitindo, m.tomadorNome.ifBlank { m.apelido }, mesParaTela(m.mes))
            },
            false,
        )
    }
    substituta?.takeIf { pendente == null }?.let { sub ->
        Card(
            colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.tertiaryContainer),
            modifier = Modifier.fillMaxWidth(),
        ) {
            Column(Modifier.padding(14.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Text(stringResource(R.string.substituindo_titulo, sub.numero), style = MaterialTheme.typography.titleMedium)
                Text(stringResource(R.string.substituindo_texto, sub.numero))
                Text(stringResource(R.string.substituir_motivo), style = MaterialTheme.typography.titleSmall)
                EscolherMotivo(motivosSubstituicao(), motivoSubst, livre) { motivoSubst = it }
                CampoJustificativa(textoSubst, { textoSubst = it }, stringResource(R.string.substituir_texto), livre, opcional = true)
            }
        }
    }
    pendenteRuim?.let { e ->
        Card(
            colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.errorContainer),
            modifier = Modifier.fillMaxWidth(),
        ) {
            Column(Modifier.padding(14.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
                Text(stringResource(R.string.pendente_titulo), style = MaterialTheme.typography.titleMedium)
                Text(mensagem(e, generico))
                BotaoContornado(
                    enabled = !ocupado,
                    onClick = { confirmarDesistir = true },
                    modifier = Modifier.fillMaxWidth(),
                ) { Text(stringResource(R.string.pendente_desistir)) }
            }
        }
    }
    pendente?.let { p ->
        Card(
            colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.errorContainer),
            modifier = Modifier.fillMaxWidth(),
        ) {
            Column(Modifier.padding(14.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
                Text(stringResource(R.string.pendente_titulo), style = MaterialTheme.typography.titleMedium)
                Text(stringResource(R.string.pendente_texto, p.numeroDps.toString(), p.serie, p.motivo))
                Button(
                    enabled = !ocupado,
                    onClick = { enviar(p.pedido) { s -> motor.reenviarPendente(s) } },
                    modifier = Modifier.fillMaxWidth(),
                ) { Text(stringResource(R.string.pendente_tentar)) }
                BotaoContornado(
                    enabled = !ocupado,
                    onClick = { confirmarDesistir = true },
                    modifier = Modifier.fillMaxWidth(),
                ) { Text(stringResource(R.string.pendente_desistir)) }
            }
        }
    }
    val docOk = when (documento.length) {
        0 -> true
        11 -> cpfValido(documento)
        14 -> cnpjValido(documento)
        else -> false
    }
    Text(stringResource(R.string.tomador), style = MaterialTheme.typography.titleSmall)
    // MEI (regra E0061 da Sefin): a substituta nao muda o valor nem o cliente identificado
    val travadoMei = mei && substituta != null
    if (temClientes && livre && !travadoMei) {
        BotaoContornado(onClick = { escolhendoCliente = true }, modifier = Modifier.fillMaxWidth()) {
            Text(stringResource(R.string.escolher_cliente))
        }
    }
    Campo(
        documento, { documento = Mascaras.limparDocumento(it) }, stringResource(R.string.cpf_cnpj),
        when {
            travadoMei -> stringResource(R.string.substituir_mei_travado)
            !docOk -> stringResource(R.string.documento_invalido)
            else -> stringResource(R.string.documento_ajuda)
        },
        erro = !docOk, habilitado = livre && !travadoMei, mascara = Mascara.DOCUMENTO,
    )
    Campo(nome, { nome = it.take(150) }, stringResource(R.string.nome_cliente), habilitado = livre)
    Text(stringResource(R.string.servico), style = MaterialTheme.typography.titleSmall)
    if (temServicos && livre) {
        BotaoContornado(onClick = { escolhendoServico = true }, modifier = Modifier.fillMaxWidth()) {
            Text(stringResource(R.string.escolher_servico))
        }
    }
    // com os 6 digitos, a descricao oficial aparece embaixo do codigo (confere o que foi digitado)
    val codigoAchado = remember(codigo) { if (codigo.length == 6) codigoServicoNacional(codigo) else null }
    Campo(
        codigo, { codigo = it.filter(Char::isDigit).take(6) }, stringResource(R.string.codigo_servico),
        when {
            codigoAchado != null -> codigoAchado.descricao
            codigo.length == 6 -> stringResource(R.string.codigo_servico_nao_consta)
            else -> stringResource(R.string.codigo_servico_ajuda)
        },
        numerico = true, habilitado = livre, erro = codigo.length == 6 && codigoAchado == null,
        mascara = Mascara.CODIGO_SERVICO,
    )
    if (livre) {
        BotaoContornado(onClick = { procurandoCodigo = true }, modifier = Modifier.fillMaxWidth()) {
            Text(stringResource(R.string.codigo_servico_procurar))
        }
    }
    Campo(descricao, { descricao = it.take(2000) }, stringResource(R.string.descricao_servico), habilitado = livre)
    Campo(
        valor, { valor = Mascaras.digitarValor(it) }, stringResource(R.string.valor),
        stringResource(if (travadoMei) R.string.substituir_mei_travado else R.string.valor_ajuda),
        habilitado = livre && !travadoMei, mascara = Mascara.VALOR, erro = valor.isNotEmpty() && !Mascaras.valorServe(valor),
        teclado = KeyboardType.Decimal,
    )
    // MEI nao tem ISS retido (regra E0583 da Sefin)
    if (!mei) {
        Row(
            Modifier
                .fillMaxWidth()
                .selectable(selected = issRetido, enabled = livre, onClick = { issRetido = !issRetido }),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Checkbox(checked = issRetido, enabled = livre, onCheckedChange = { issRetido = it })
            Column {
                Text(stringResource(R.string.iss_retido))
                Text(
                    stringResource(
                        when {
                            issRetido && documento.isEmpty() -> R.string.iss_retido_sem_cliente
                            // gravada antes de a nota de todo mes guardar isto
                            daMensal != null && daMensal?.issRetido == null && !issRetido -> R.string.iss_retido_mensal
                            else -> R.string.iss_retido_ajuda
                        }
                    ),
                    style = MaterialTheme.typography.bodySmall,
                )
            }
        }
    }
    Row(
        Modifier
            .fillMaxWidth()
            .selectable(selected = salvar, onClick = { salvar = !salvar }),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Checkbox(checked = salvar, onCheckedChange = { salvar = it })
        Text(stringResource(R.string.salvar_para_proximas))
    }
    val textoOk = textoSubst.isBlank() || justificativaOk(textoSubst)
    val retencaoOk = mei || !issRetido || documento.isNotEmpty()
    val pronto = docOk && retencaoOk && (documento.isEmpty() || nome.isNotBlank()) && codigo.length == 6 &&
        descricao.isNotBlank() && valor.any { it in '1'..'9' } && Mascaras.valorServe(valor) && (substituta == null || textoOk)
    if (pendente == null) {
        Button(
            enabled = pronto && !ocupado && pendenteRuim == null,
            onClick = {
                val doc = documento
                val quanto = Mascaras.valorCompleto(Mascaras.limparValor(valor))
                val substituindo = substituta != null
                escopo.launch {
                    // a lista que nao se le nao trava a emissao: a propria emissao abre a mesma pasta e diz o erro
                    notaIgual = if (substituindo) {
                        null
                    } else {
                        withContext(Dispatchers.IO) { runCatching { motor.notasEmitidas() } }
                            // CALADO-OK: sem a lista nao ha o aviso de nota igual; a propria emissao abre a mesma pasta e diz o erro
                            .getOrDefault(emptyList())
                            .firstOrNull { notaIgualA(it, doc, quanto, java.time.LocalDate.now(java.time.ZoneOffset.ofHours(-3)).toString()) }
                            ?.numero
                    }
                    confirmar = true
                }
            },
            modifier = Modifier.fillMaxWidth(),
        ) { Text(stringResource(if (substituta != null) R.string.substituir_emitir else R.string.emitir)) }
    }
    if (confirmar) {
        AlertDialog(
            onDismissRequest = { confirmar = false },
            title = { Text(stringResource(R.string.emitir_confirmar_titulo)) },
            text = {
                val para = if (nome.isBlank()) stringResource(R.string.cliente_nao_identificado) else nome
                val sub = substituta
                val texto = if (sub == null) {
                    stringResource(R.string.emitir_confirmar_texto, Mascaras.valorCompleto(Mascaras.limparValor(valor)), para)
                } else {
                    stringResource(
                        R.string.substituir_confirmar_texto, Mascaras.valorCompleto(Mascaras.limparValor(valor)), para, sub.numero,
                    )
                }
                val iss = stringResource(if (issRetido) R.string.confirmar_iss_retido else R.string.confirmar_iss_nao_retido)
                val valeOuNao = stringResource(if (producao) R.string.emitir_aviso_producao else R.string.emitir_aviso_teste)
                // a data sai do relogio do aparelho: errado, a nota cairia noutro dia (e noutro mes) sem ninguem ver
                val dia = java.time.LocalDate.now(java.time.ZoneOffset.ofHours(-3)).toString()
                Column(Modifier.verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(10.dp)) {
                    Text(stringResource(R.string.emitir_confirmar_data, dataParaTela(dia)))
                    // aparelho novo (ou reinstalado) recomeca do 1, e cada envio esbarrava numa nota antiga
                    if (primeiraDoAparelho) {
                        Text(stringResource(R.string.emitir_primeira_do_aparelho), color = MaterialTheme.colorScheme.error)
                    }
                    notaIgual?.let { Aviso(stringResource(R.string.emitir_nota_igual, it), true) }
                    Text(if (mei) "$texto\n\n$valeOuNao" else "$texto\n\n$iss\n\n$valeOuNao")
                }
            },
            confirmButton = {
                BotaoDeTexto(onClick = {
                    confirmar = false
                    val pedido = PedidoServico(documento, nome, codigo, descricao, Mascaras.limparValor(valor), issRetido && !mei)
                    val sub = substituta
                    if (sub == null) {
                        enviar(pedido) { s -> motor.emitir(s, pedido) }
                    } else {
                        enviar(pedido) { s -> motor.substituir(s, sub.chave, motivoSubst, textoSubst, pedido) }
                    }
                }) { Text(stringResource(R.string.emitir)) }
            },
            dismissButton = { BotaoDeTexto(onClick = { confirmar = false }) { Text(stringResource(R.string.revisar)) } },
        )
    }
    if (confirmarDesistir) {
        val p = pendente
        AlertDialog(
            onDismissRequest = { confirmarDesistir = false },
            title = { Text(stringResource(R.string.pendente_desistir_titulo)) },
            text = {
                Text(
                    if (p == null) {
                        stringResource(R.string.pendente_desistir_ilegivel)
                    } else {
                        stringResource(R.string.pendente_desistir_texto, p.numeroDps.toString(), p.serie)
                    },
                )
            },
            confirmButton = {
                BotaoDeTexto(onClick = {
                    confirmarDesistir = false
                    // a mensagem da tentativa abandonada sai junto
                    resultado = null
                    // a leitura que falhou uma vez pode dar certo agora: relida, a pendente volta a' tela em vez de se apagar
                    if (podeDesistir(p != null) { motor.pendente() }) {
                        runCatching { motor.desistirPendente() }
                            .onFailure { resultado = Desfecho(mensagem(it, generico), false) }
                    }
                    runCatching { motor.pendente() }.let {
                        pendente = it.getOrNull()
                        pendenteRuim = it.exceptionOrNull()
                    }
                    if (pendente == null && pendenteDeAntes) {
                        pendenteDeAntes = false
                        preenchida = -1
                        refazer++
                    }
                }) { Text(stringResource(R.string.pendente_desistir_sim)) }
            },
            dismissButton = {
                BotaoDeTexto(onClick = { confirmarDesistir = false }) { Text(stringResource(R.string.pendente_desistir_nao)) }
            },
        )
    }
    if (escolhendoCliente) {
        EscolherSalvo(
            titulo = stringResource(R.string.escolher_cliente),
            buscar = { motor.clientes(it) },
            chave = { it.apelido },
            linha1 = { it.nome },
            linha2 = { documentoParaTela(it.documento) },
            escolher = { c ->
                documento = c.documento
                nome = c.nome
                escolhendoCliente = false
            },
            apagar = { c -> motor.apagarCliente(c.apelido); versaoSalvos++ },
            fechar = { escolhendoCliente = false },
        )
    }
    if (escolhendoServico) {
        EscolherSalvo(
            titulo = stringResource(R.string.escolher_servico),
            buscar = { motor.servicos(it) },
            chave = { it.codigo },
            linha1 = { it.descricao },
            linha2 = {
                val cod = Mascaras.codigoServico(it.codigoServico)
                if (it.valor.isEmpty()) {
                    stringResource(R.string.servico_salvo_codigo, cod)
                } else {
                    stringResource(R.string.servico_salvo_codigo_valor, cod, Mascaras.valorCompleto(Mascaras.limparValor(it.valor)))
                }
            },
            escolher = { sv ->
                codigo = sv.codigoServico
                descricao = sv.descricao
                if (sv.valor.isNotEmpty()) valor = Mascaras.limparValor(sv.valor)
                escolhendoServico = false
            },
            apagar = { sv -> motor.apagarServico(sv.codigo); versaoSalvos++ },
            fechar = { escolhendoServico = false },
        )
    }
    if (procurandoCodigo) {
        EscolherSalvo(
            titulo = stringResource(R.string.codigo_servico_procurar),
            buscar = { procurarCodigosServico(it) },
            chave = { it.codigo },
            linha1 = { it.descricao },
            linha2 = { stringResource(R.string.servico_salvo_codigo, Mascaras.codigoServico(it.codigo)) },
            escolher = { c ->
                codigo = c.codigo
                procurandoCodigo = false
            },
            fechar = { procurandoCodigo = false },
            dica = stringResource(R.string.codigo_servico_busca_dica),
        )
    }
    if (ocupado) {
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
            CircularProgressIndicator()
            Text(stringResource(R.string.emitir_enviando))
        }
    }
    resultado?.let { d ->
        Aviso(d.texto, !d.ok)
        if (d.ok && d.chave.isNotEmpty()) AcoesDaNota(motor, d.chave, d.numero)
    }
}

/**
 * A lista das notas emitidas neste aparelho, no ambiente configurado: tocar abre o PDF e o envio e, na nota que vale,
 * corrigir (emitir a substituta, pela tela Emitir) ou cancelar.
 */
@Composable
private fun TelaNotas(
    motor: Motor,
    senhas: Senhas,
    repetirTodoMes: (PedidoServico) -> Unit,
    usarDados: (NotaEmitida, substituir: Boolean) -> Unit,
) {
    val contexto = LocalContext.current
    val escopo = rememberCoroutineScope()
    var notas by remember { mutableStateOf<List<NotaEmitida>?>(null) }
    var falha by remember { mutableStateOf<String?>(null) }
    var aberta by remember { mutableStateOf<NotaEmitida?>(null) }
    var cancelando by rememberSaveable(stateSaver = NotaBase.guarda) { mutableStateOf(null) }
    // o desfecho do ultimo cancelamento ou conferencia; `podeConferir` = sem resposta da Receita
    var desfecho by rememberSaveable(stateSaver = Desfecho.guarda) { mutableStateOf(null) }
    var podeConferir by rememberSaveable(stateSaver = NotaBase.guarda) { mutableStateOf(null) }
    // o pedido no ar e' do processo: com ele nao se sai desta tela, e a tela recriada no meio dele o encontra
    var ocupado by emitindo
    var versao by remember { mutableIntStateOf(0) }
    val producao = remember { runCatching { motor.empresa().producao }.getOrDefault(false) }
    val generico = stringResource(R.string.falha_generica)
    androidx.compose.runtime.LaunchedEffect(versao) {
        withContext(Dispatchers.IO) { runCatching { motor.notasEmitidas() } }
            .onSuccess { notas = it }
            .onFailure { falha = mensagem(it, generico) }
    }

    // a tela recriada no meio do pedido mostra o desfecho de verdade e relê a lista
    androidx.compose.runtime.LaunchedEffect(enviosTerminados.intValue) {
        desfechoDoCancelamento?.let { (d, conferir) ->
            desfecho = d
            podeConferir = conferir
            desfechoDoCancelamento = null
            versao++
        }
    }

    // a chamada que espera a senha do certificado (de quem nao a guardou neste aparelho)
    var esperaSenha by remember { mutableStateOf<((String) -> Unit)?>(null) }
    val comDono = lembrarDono()
    val semDono = stringResource(R.string.dono_desistiu)

    /** Chama a Receita fora da linha da tela, com a senha guardada ou a `digitada`, e relê a lista no fim. */
    fun naReceita(n: NotaBase, digitada: String? = null, chamada: (String) -> String) {
        // um pedido a Receita por vez: o segundo toque nao manda o mesmo evento de novo
        if (ocupado) return
        if (digitada == null && senhas.pedeDono) {
            comDono({ desfecho = Desfecho(semDono, false) }) {
                senhas.ler().let { if (it == null) esperaSenha = { d -> naReceita(n, d, chamada) } else naReceita(n, it, chamada) }
            }
            return
        }
        val s = digitada ?: senhas.ler()
        if (s == null) {
            esperaSenha = { naReceita(n, it, chamada) }
            return
        }
        ocupado = true
        desfecho = null
        podeConferir = null
        desfechoDoCancelamento = null
        // vai ate' o fim mesmo com a tela recriada no meio: a Receita ja' tem o pedido, e o desfecho nao pode se perder
        escopo.launch(start = CoroutineStart.UNDISPATCHED) {
            withContext(NonCancellable) {
                val r = withContext(Dispatchers.IO) { runCatching { chamada(s) } }
                val d = r.fold({ Desfecho(it, true) }, { Desfecho(mensagem(it, generico), false) })
                // so' a falha sem resposta deixa conferir depois (a mensagem do motor ja diz isso)
                val semResposta = r.isFailure && r.exceptionOrNull()?.message?.contains("Conferir") == true
                desfechoDoCancelamento = Pair(d, n.takeIf { semResposta })
                ocupado = false
                enviosTerminados.intValue++
            }
        }
    }

    fun conferir(n: NotaBase) = naReceita(n) { s ->
        contexto.getString(
            if (motor.conferirCancelamento(s, n.chave)) R.string.conferir_atualizada else R.string.conferir_ainda_vale,
        )
    }

    Text(
        stringResource(if (producao) R.string.notas_explicacao_producao else R.string.notas_explicacao_teste),
        style = MaterialTheme.typography.bodyMedium,
    )
    PacoteParaOContador(motor)
    esperaSenha?.let { usar -> PedirSenha({ esperaSenha = null }, usar) }
    falha?.let { Aviso(it, true) }
    if (ocupado) {
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
            CircularProgressIndicator()
            Text(stringResource(R.string.cancelar_enviando))
        }
    }
    desfecho?.let { Aviso(it.texto, !it.ok) }
    podeConferir?.let { n ->
        BotaoContornado(
            enabled = !ocupado,
            onClick = { conferir(n) },
            modifier = Modifier.fillMaxWidth(),
        ) { Text(stringResource(R.string.nota_conferir_cancelamento)) }
    }
    val lista = notas
    when {
        lista == null && falha == null -> CircularProgressIndicator()
        lista.isNullOrEmpty() -> if (falha == null) Text(stringResource(R.string.notas_nenhuma))
        else -> {
            Text(
                stringResource(R.string.notas_toque),
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
            lista.forEach { n -> LinhaDaNota(n) { aberta = n } }
        }
    }
    aberta?.let { n ->
        AlertDialog(
            onDismissRequest = { aberta = null },
            title = { Text(stringResource(R.string.nota_dialogo_titulo, n.numero)) },
            text = {
                Column(
                    Modifier.verticalScroll(rememberScrollState()),
                    verticalArrangement = Arrangement.spacedBy(10.dp),
                ) {
                    Text(stringResource(R.string.nota_dialogo_texto, dataParaTela(n.data), clienteParaTela(n), n.valor))
                    if (n.situacao != "autorizada") {
                        Text(
                            stringResource(R.string.nota_situacao, n.situacao),
                            color = MaterialTheme.colorScheme.error,
                        )
                    }
                    Text(
                        stringResource(R.string.nota_chave, n.chave),
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                    AcoesDaNota(motor, n.chave, n.numero)
                    // com um pedido no ar, outro cancelamento seria descartado calado e a tela Emitir abriria travada
                    BotaoContornado(
                        enabled = !ocupado,
                        onClick = { aberta = null; usarDados(n, false) },
                        modifier = Modifier.fillMaxWidth(),
                    ) { Text(stringResource(R.string.nota_repetir)) }
                    BotaoContornado(
                        enabled = !ocupado,
                        onClick = {
                            aberta = null
                            runCatching { motor.pedidoDaNota(n.chave) }
                                .onSuccess(repetirTodoMes)
                                .onFailure { desfecho = Desfecho(mensagem(it, generico), false) }
                        },
                        modifier = Modifier.fillMaxWidth(),
                    ) { Text(stringResource(R.string.nota_repetir_todo_mes)) }
                    if (n.situacao == "autorizada") {
                        Text(
                            stringResource(R.string.nota_corrigir_dica),
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                        BotaoContornado(
                            enabled = !ocupado,
                            onClick = { aberta = null; usarDados(n, true) },
                            modifier = Modifier.fillMaxWidth(),
                        ) { Text(stringResource(R.string.nota_substituir)) }
                        BotaoContornado(
                            enabled = !ocupado,
                            onClick = { aberta = null; cancelando = NotaBase(n) },
                            modifier = Modifier.fillMaxWidth(),
                        ) { Text(stringResource(R.string.nota_cancelar), color = MaterialTheme.colorScheme.error) }
                        // sempre aqui: o cancelamento sem resposta se confere depois, mesmo saindo da tela
                        BotaoContornado(
                            enabled = !ocupado,
                            onClick = { aberta = null; conferir(NotaBase(n)) },
                            modifier = Modifier.fillMaxWidth(),
                        ) { Text(stringResource(R.string.nota_conferir_cancelamento)) }
                    }
                }
            },
            confirmButton = { BotaoDeTexto(onClick = { aberta = null }) { Text(stringResource(R.string.fechar)) } },
        )
    }
    cancelando?.let { n ->
        DialogoCancelar(n, producao, fechar = { cancelando = null }) { motivo, justificativa ->
            cancelando = null
            naReceita(n) { s -> motor.cancelar(s, n.chave, motivo, justificativa) }
        }
    }
}

/** O pacote do mes (XML e lista num ZIP) para mandar ao contador: escolhe o mes e envia pelo app que a pessoa quiser. */
@Composable
private fun PacoteParaOContador(motor: Motor) {
    val contexto = LocalContext.current
    val escopo = rememberCoroutineScope()
    // comeca no mes passado: o contador pede o mes que fechou. O mes e' o de Brasilia (o das notas), nao o do fuso do
    // aparelho: perto da virada, noutro fuso, o "mes que fechou" seria outro
    val brasilia = java.time.ZoneOffset.ofHours(-3)
    var mes by remember { mutableStateOf(java.time.YearMonth.now(brasilia).minusMonths(1)) }
    var ocupado by remember { mutableStateOf(false) }
    var desfecho by remember { mutableStateOf<Desfecho?>(null) }
    val generico = stringResource(R.string.falha_generica)
    val nomeDoMes = mes.format(java.time.format.DateTimeFormatter.ofPattern("MMMM 'de' yyyy", java.util.Locale.forLanguageTag("pt-BR")))
    Card(modifier = Modifier.fillMaxWidth()) {
        Column(Modifier.padding(14.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            Text(stringResource(R.string.pacote_titulo), style = MaterialTheme.typography.titleMedium)
            Row(verticalAlignment = Alignment.CenterVertically) {
                IconButton(onClick = { mes = mes.minusMonths(1); desfecho = null }) {
                    Icon(Icons.AutoMirrored.Filled.ArrowBack, contentDescription = stringResource(R.string.pacote_mes_anterior))
                }
                Text(nomeDoMes, style = MaterialTheme.typography.titleSmall, modifier = Modifier.weight(1f))
                IconButton(
                    enabled = mes < java.time.YearMonth.now(brasilia),
                    onClick = { mes = mes.plusMonths(1); desfecho = null },
                ) {
                    Icon(Icons.AutoMirrored.Filled.KeyboardArrowRight, contentDescription = stringResource(R.string.pacote_mes_seguinte))
                }
            }
            Button(
                enabled = !ocupado,
                onClick = {
                    ocupado = true
                    desfecho = null
                    val escolhido = mes.toString()
                    escopo.launch {
                        val r = withContext(Dispatchers.IO) {
                            runCatching {
                                val p = motor.pacoteDoMes(escolhido)
                                p to Arquivos.preparar(contexto, p.caminho, "notas-$escolhido.zip")
                            }
                        }
                        ocupado = false
                        r.onSuccess { (p, uri) ->
                            desfecho = Desfecho((listOf(p.resumo) + p.avisos).joinToString("\n"), true)
                            Arquivos.compartilhar(
                                contexto, uri, "application/zip",
                                contexto.getString(R.string.pacote_assunto, nomeDoMes),
                                contexto.getString(R.string.pacote_texto, nomeDoMes, p.resumo),
                                contexto.getString(R.string.nota_compartilhar_titulo),
                            )
                        }.onFailure { desfecho = Desfecho(mensagem(it, generico), false) }
                    }
                },
                modifier = Modifier.fillMaxWidth(),
            ) { Text(stringResource(R.string.pacote_enviar)) }
            if (ocupado) CircularProgressIndicator(Modifier.size(24.dp))
            desfecho?.let { Text(it.texto, style = MaterialTheme.typography.bodySmall, color = if (it.ok) Color.Unspecified else MaterialTheme.colorScheme.error) }
        }
    }
}

/** Motivo e justificativa do cancelamento; o botao so' liga com os dois certos. */
@Composable
private fun DialogoCancelar(
    n: NotaBase,
    producao: Boolean,
    fechar: () -> Unit,
    cancelar: (motivo: String, justificativa: String) -> Unit,
) {
    val motivos = remember { motivosCancelamento() }
    var motivo by rememberSaveable { mutableStateOf<String?>(null) }
    var justificativa by rememberSaveable { mutableStateOf("") }
    SegurarOAviso(motivo != null || justificativa.isNotEmpty())
    AlertDialog(
        // o toque fora nao joga fora o que foi digitado: com mudanca, so' os botoes saem
        onDismissRequest = { if (motivo == null && justificativa.isEmpty()) fechar() },
        title = { Text(stringResource(R.string.cancelar_titulo, n.numero)) },
        text = {
            Column(
                Modifier.verticalScroll(rememberScrollState()),
                verticalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                if (producao) {
                    Text(stringResource(R.string.cancelar_producao), color = MaterialTheme.colorScheme.error)
                }
                Text(stringResource(R.string.cancelar_motivo), style = MaterialTheme.typography.titleSmall)
                EscolherMotivo(motivos, motivo, true) { motivo = it }
                CampoJustificativa(justificativa, { justificativa = it }, stringResource(R.string.cancelar_justificativa), true)
            }
        },
        confirmButton = {
            BotaoDeTexto(
                enabled = motivo != null && justificativaOk(justificativa),
                onClick = { cancelar(motivo ?: return@BotaoDeTexto, justificativa) },
            ) { Text(stringResource(R.string.cancelar_confirmar), color = MaterialTheme.colorScheme.error) }
        },
        dismissButton = { BotaoDeTexto(onClick = fechar) { Text(stringResource(R.string.cancelar_voltar)) } },
    )
}

/** O texto do motivo como a tela mostra (com acento); codigo desconhecido usa o texto da biblioteca. */
@Composable
private fun rotuloDoMotivo(m: Motivo): String = when (m.codigo) {
    "1" -> stringResource(R.string.motivo_canc_1)
    "2" -> stringResource(R.string.motivo_canc_2)
    "9" -> stringResource(R.string.motivo_canc_9)
    "01" -> stringResource(R.string.motivo_subst_01)
    "02" -> stringResource(R.string.motivo_subst_02)
    "03" -> stringResource(R.string.motivo_subst_03)
    "04" -> stringResource(R.string.motivo_subst_04)
    "05" -> stringResource(R.string.motivo_subst_05)
    "99" -> stringResource(R.string.motivo_subst_99)
    else -> m.texto
}

@Composable
private fun EscolherMotivo(motivos: List<Motivo>, escolhido: String?, habilitado: Boolean, escolher: (String) -> Unit) {
    motivos.forEach { m ->
        Row(
            Modifier
                .fillMaxWidth()
                .selectable(selected = escolhido == m.codigo, enabled = habilitado, onClick = { escolher(m.codigo) }),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            RadioButton(selected = escolhido == m.codigo, enabled = habilitado, onClick = { escolher(m.codigo) })
            Text(rotuloDoMotivo(m))
        }
    }
}

/** Quantos caracteres a Receita conta: espacos repetidos e das pontas nao valem. */
private fun caracteresDaJustificativa(texto: String): Int = texto.trim().split(Regex("\\s+")).filter { it.isNotEmpty() }
    .joinToString(" ").length

private fun justificativaOk(texto: String): Boolean =
    caracteresDaJustificativa(texto).toUInt() in justificativaMinimo()..justificativaMaximo()

@Composable
private fun CampoJustificativa(
    valor: String,
    mudar: (String) -> Unit,
    rotulo: String,
    habilitado: Boolean,
    opcional: Boolean = false,
) {
    val n = caracteresDaJustificativa(valor)
    val minimo = justificativaMinimo().toInt()
    val maximo = justificativaMaximo().toInt()
    OutlinedTextField(
        value = valor,
        onValueChange = { mudar(it.take(maximo + 40)) },
        enabled = habilitado,
        label = { Text(rotulo) },
        supportingText = { Text(stringResource(R.string.justificativa_contador, n, minimo, maximo)) },
        isError = (n > 0 || !opcional) && valor.isNotEmpty() && n !in minimo..maximo,
        minLines = 2,
        modifier = Modifier.fillMaxWidth(),
    )
}

@Composable
private fun LinhaDaNota(n: NotaEmitida, abrir: () -> Unit) {
    val cores = MaterialTheme.colorScheme
    Card(
        modifier = Modifier
            .fillMaxWidth()
            .clickable(onClick = abrir),
    ) {
        Row(Modifier.padding(14.dp), verticalAlignment = Alignment.CenterVertically) {
            Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                Text(
                    stringResource(R.string.nota_linha_titulo, n.numero, dataParaTela(n.data)),
                    style = MaterialTheme.typography.titleSmall,
                )
                Text(clienteParaTela(n), style = MaterialTheme.typography.bodyMedium)
                if (n.situacao != "autorizada") {
                    Text(
                        stringResource(R.string.nota_situacao, n.situacao),
                        style = MaterialTheme.typography.bodySmall,
                        color = cores.error,
                    )
                }
            }
            Text(stringResource(R.string.nota_valor, n.valor), style = MaterialTheme.typography.titleSmall)
        }
    }
}

/** Ver o PDF, enviar o PDF e enviar o XML de uma nota. O PDF e' gerado na hora (marca d'agua se cancelada). */
@Composable
private fun AcoesDaNota(motor: Motor, chave: String, numero: String) {
    val contexto = LocalContext.current
    val escopo = rememberCoroutineScope()
    var ocupado by remember { mutableStateOf(false) }
    var falha by remember { mutableStateOf<String?>(null) }
    val generico = stringResource(R.string.falha_generica)

    /** Prepara o arquivo fora da linha da tela e entrega a `usar`. */
    fun comArquivo(pdf: Boolean, usar: (android.net.Uri) -> Unit) {
        ocupado = true
        falha = null
        escopo.launch {
            val r = withContext(Dispatchers.IO) {
                runCatching {
                    val caminho = if (pdf) motor.danfse(chave) else motor.xmlDaNota(chave)
                    Arquivos.preparar(contexto, caminho, Arquivos.nome(numero, chave, if (pdf) "pdf" else "xml"))
                }
            }
            ocupado = false
            r.onSuccess(usar).onFailure { falha = mensagem(it, generico) }
        }
    }

    fun compartilhar(uri: android.net.Uri, tipo: String) = Arquivos.compartilhar(
        contexto, uri, tipo,
        contexto.getString(R.string.nota_compartilhar_assunto, numero),
        contexto.getString(R.string.nota_compartilhar_texto, numero, chave),
        contexto.getString(R.string.nota_compartilhar_titulo),
    )

    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Button(
            enabled = !ocupado,
            onClick = { comArquivo(true) { compartilhar(it, "application/pdf") } },
            modifier = Modifier.fillMaxWidth(),
        ) { Text(stringResource(R.string.nota_compartilhar_pdf)) }
        BotaoContornado(
            enabled = !ocupado,
            onClick = {
                comArquivo(true) {
                    if (!Arquivos.abrirPdf(contexto, it)) falha = contexto.getString(R.string.nota_sem_visualizador)
                }
            },
            modifier = Modifier.fillMaxWidth(),
        ) { Text(stringResource(R.string.nota_ver_pdf)) }
        BotaoContornado(
            enabled = !ocupado,
            onClick = { comArquivo(false) { compartilhar(it, "text/xml") } },
            modifier = Modifier.fillMaxWidth(),
        ) { Text(stringResource(R.string.nota_compartilhar_xml)) }
        if (ocupado) {
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                CircularProgressIndicator(Modifier.size(24.dp))
                Text(stringResource(R.string.nota_preparando))
            }
        }
        falha?.let { Aviso(it, true) }
    }
}

/** `AAAA-MM-DD` -> `DD/MM/AAAA`; outro formato volta como veio. */
internal fun dataParaTela(d: String): String =
    if (d.length == 10 && d[4] == '-' && d[7] == '-') "${d.substring(8)}/${d.substring(5, 7)}/${d.substring(0, 4)}" else d

/** O nome do cliente da nota, ou o documento mascarado, ou "cliente nao identificado". */
@Composable
private fun clienteParaTela(n: NotaEmitida): String = when {
    n.tomadorNome.isNotBlank() -> n.tomadorNome
    n.tomadorDocumento.isNotEmpty() -> documentoParaTela(n.tomadorDocumento)
    else -> stringResource(R.string.cliente_nao_identificado)
}

/**
 * Salva o cliente (quando identificado) e o servico da nota autorizada. Devolve vazio se deu certo, ou a
 * mensagem do que nao foi salvo (a nota ja foi emitida: a falha aqui nao a desfaz).
 */
private fun salvarDoPedido(motor: Motor, p: PedidoServico, generico: String): String {
    val falhas = mutableListOf<String>()
    if (p.tomadorDocumento.isNotEmpty() && p.tomadorNome.isNotBlank()) {
        runCatching { motor.salvarCliente(p.tomadorDocumento, p.tomadorNome) }
            .onFailure { falhas += mensagem(it, generico) }
    }
    runCatching { motor.salvarServico(p.codigoServico, p.descricao, p.valor) }
        .onFailure { falhas += mensagem(it, generico) }
    return falhas.joinToString("; ")
}

/** CPF com o meio a mostra (LGPD); CNPJ inteiro, com pontuacao. */
internal fun documentoParaTela(d: String): String = when (d.length) {
    11 -> "***.${d.substring(3, 6)}.${d.substring(6, 9)}-**"
    14 -> "${d.substring(0, 2)}.${d.substring(2, 5)}.${d.substring(5, 8)}/${d.substring(8, 12)}-${d.substring(12)}"
    else -> d
}

/**
 * Uma lista com busca: tocar escolhe. Com `apagar` (cadastros salvos), a lixeira apaga, depois de confirmar. Com
 * `dica` (tabelas, que so' mostram o que se procura), a dica aparece enquanto a busca esta vazia.
 */
@Composable
internal fun <T> EscolherSalvo(
    titulo: String,
    buscar: (String) -> List<T>,
    chave: (T) -> String,
    linha1: @Composable (T) -> String,
    linha2: @Composable (T) -> String,
    escolher: (T) -> Unit,
    fechar: () -> Unit,
    apagar: ((T) -> Unit)? = null,
    dica: String? = null,
) {
    var busca by remember { mutableStateOf("") }
    var versao by remember { mutableIntStateOf(0) }
    var lista by remember { mutableStateOf<List<T>>(emptyList()) }
    var paraApagar by remember { mutableStateOf<T?>(null) }
    // a lista que nao se le aparece como falha, nao como "nenhum salvo"
    var falhaDaLista by remember { mutableStateOf<String?>(null) }
    // o item que nao se apaga diz por que (antes o dialogo fechava como se tivesse apagado)
    var falhaAoApagar by remember { mutableStateOf<String?>(null) }
    val generico = stringResource(R.string.falha_generica)
    androidx.compose.runtime.LaunchedEffect(busca, versao) {
        val lida = withContext(Dispatchers.IO) { runCatching { buscar(busca) } }
        lista = lida.getOrDefault(emptyList())
        falhaDaLista = lida.exceptionOrNull()?.let { mensagem(it, generico) }
    }
    AlertDialog(
        onDismissRequest = fechar,
        title = { Text(titulo) },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                OutlinedTextField(
                    value = busca,
                    onValueChange = { busca = it.take(60) },
                    label = { Text(stringResource(R.string.buscar)) },
                    singleLine = true,
                    modifier = Modifier.fillMaxWidth(),
                )
                falhaDaLista?.let { Aviso(it, true) }
                falhaAoApagar?.let { Aviso(it, true) }
                Column(
                    Modifier
                        .heightIn(max = 360.dp)
                        .verticalScroll(rememberScrollState()),
                ) {
                    if (lista.isEmpty()) {
                        Text(
                            if (dica != null && busca.isBlank()) dica else stringResource(R.string.nada_encontrado),
                            style = MaterialTheme.typography.bodyMedium,
                            modifier = Modifier.padding(vertical = 12.dp),
                        )
                    }
                    lista.forEach { item ->
                        Row(
                            Modifier
                                .fillMaxWidth()
                                .clickable { escolher(item) }
                                .padding(vertical = 8.dp),
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            Column(Modifier.weight(1f)) {
                                Text(linha1(item), style = MaterialTheme.typography.bodyLarge)
                                Text(
                                    linha2(item),
                                    style = MaterialTheme.typography.bodySmall,
                                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                                )
                            }
                            if (apagar != null) {
                                IconButton(onClick = { paraApagar = item }) {
                                    Icon(
                                        Icons.Filled.Delete,
                                        contentDescription = stringResource(R.string.apagar_item, chave(item)),
                                    )
                                }
                            }
                        }
                    }
                }
            }
        },
        confirmButton = { BotaoDeTexto(onClick = fechar) { Text(stringResource(R.string.fechar)) } },
    )
    paraApagar?.let { item ->
        AlertDialog(
            onDismissRequest = { paraApagar = null },
            title = { Text(stringResource(R.string.apagar_titulo)) },
            text = { Text(linha1(item)) },
            confirmButton = {
                BotaoDeTexto(onClick = {
                    falhaAoApagar = runCatching { apagar?.invoke(item) }.exceptionOrNull()?.let { mensagem(it, generico) }
                    paraApagar = null
                    versao++
                }) { Text(stringResource(R.string.apagar)) }
            },
            dismissButton = { BotaoDeTexto(onClick = { paraApagar = null }) { Text(stringResource(R.string.cancelar)) } },
        )
    }
}
