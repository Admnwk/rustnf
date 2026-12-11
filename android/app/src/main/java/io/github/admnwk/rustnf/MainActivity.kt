// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

package io.github.admnwk.rustnf

import android.graphics.Color as CorAndroid
import android.net.Uri
import android.os.Bundle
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
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material.icons.filled.Check
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.Checkbox
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.RadioButton
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
import androidx.compose.material3.TopAppBarDefaults
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.annotation.StringRes
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import uniffi.rustnf_ffi.Empresa
import uniffi.rustnf_ffi.ErroMotor
import uniffi.rustnf_ffi.Motor
import uniffi.rustnf_ffi.PedidoServico
import uniffi.rustnf_ffi.ResumoCertificado
import uniffi.rustnf_ffi.cnpjValido
import uniffi.rustnf_ffi.cpfValido
import uniffi.rustnf_ffi.versao

class MainActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        // a barra de cima e' sempre escura (azul-petroleo): icones claros na barra de status nos dois temas
        enableEdgeToEdge(statusBarStyle = SystemBarStyle.dark(CorAndroid.TRANSPARENT))
        val motor = Motor.novo(filesDir.absolutePath)
        val senhas = Senhas(applicationContext)
        setContent {
            TemaRustnf {
                App(motor, senhas)
            }
        }
    }
}

private enum class Tela(@get:StringRes val titulo: Int) {
    INICIO(R.string.app_name),
    EMPRESA(R.string.passo1_titulo),
    CERTIFICADO(R.string.passo2_titulo),
    EMITIR(R.string.passo3_titulo),
}

/** A mensagem de uma falha do motor, ou o texto generico para o que nao veio dele. */
private fun mensagem(e: Throwable, generico: String): String = when (e) {
    is ErroMotor.Falha -> e.mensagem
    else -> generico
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun App(motor: Motor, senhas: Senhas) {
    var tela by remember { mutableStateOf(Tela.INICIO) }
    // muda a cada gravacao para a tela inicial reler o estado
    var versaoEstado by remember { mutableIntStateOf(0) }
    BackHandler(enabled = tela != Tela.INICIO) { tela = Tela.INICIO }
    val voltar = { versaoEstado++; tela = Tela.INICIO }
    val cores = MaterialTheme.colorScheme
    val escuro = isSystemInDarkTheme()
    Scaffold(
        topBar = {
            TopAppBar(
                title = { Text(stringResource(tela.titulo)) },
                navigationIcon = {
                    if (tela != Tela.INICIO) {
                        IconButton(onClick = voltar) {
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
                Tela.EMITIR -> TelaEmitir(motor, senhas)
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
    val empresa = remember(versaoEstado) { runCatching { motor.empresa() }.getOrNull() }
    val temCertificado = remember(versaoEstado) { motor.temCertificado() }
    val temSenha = remember(versaoEstado) { senhas.ler() != null }
    val empresaPronta = empresa != null && empresa.cnpj.isNotEmpty()
    Text(stringResource(R.string.inicio_subtitulo), style = MaterialTheme.typography.bodyLarge)
    if (empresa != null && empresaPronta) {
        Text(
            stringResource(if (empresa.producao) R.string.ambiente_producao else R.string.ambiente_teste),
            style = MaterialTheme.typography.labelLarge,
            color = if (empresa.producao) MaterialTheme.colorScheme.error else MaterialTheme.colorScheme.primary,
        )
    }
    Passo(
        1, stringResource(R.string.passo1_titulo),
        if (empresa != null && empresaPronta) {
            stringResource(R.string.passo1_pronto, empresa.nome, empresa.cnpj)
        } else {
            stringResource(R.string.passo1_falta)
        },
        empresaPronta, true,
    ) { ir(Tela.EMPRESA) }
    Passo(
        2, stringResource(R.string.passo2_titulo),
        stringResource(
            when {
                !temCertificado -> R.string.passo2_sem_certificado
                !temSenha -> R.string.passo2_sem_senha
                else -> R.string.passo2_pronto
            },
        ),
        temCertificado && temSenha, true,
    ) { ir(Tela.CERTIFICADO) }
    val podeEmitir = empresaPronta && temCertificado && temSenha
    Passo(
        3, stringResource(R.string.passo3_titulo),
        stringResource(if (podeEmitir) R.string.passo3_pronto else R.string.passo3_falta),
        false, podeEmitir,
    ) { ir(Tela.EMITIR) }
    Text(
        stringResource(R.string.versao, versao()),
        style = MaterialTheme.typography.labelSmall,
        color = MaterialTheme.colorScheme.onSurfaceVariant,
    )
}

@Composable
private fun Aviso(texto: String, erro: Boolean) {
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
private fun Campo(
    valor: String,
    mudar: (String) -> Unit,
    rotulo: String,
    ajuda: String? = null,
    numerico: Boolean = false,
    erro: Boolean = false,
) {
    OutlinedTextField(
        value = valor,
        onValueChange = mudar,
        label = { Text(rotulo) },
        supportingText = ajuda?.let { { Text(it) } },
        isError = erro,
        singleLine = true,
        keyboardOptions = KeyboardOptions(keyboardType = if (numerico) KeyboardType.Number else KeyboardType.Text),
        modifier = Modifier.fillMaxWidth(),
    )
}

@Composable
private fun TelaEmpresa(motor: Motor, voltar: () -> Unit) {
    val atual = remember { runCatching { motor.empresa() }.getOrNull() }
    var cnpj by remember { mutableStateOf(atual?.cnpj ?: "") }
    var nome by remember { mutableStateOf(atual?.nome ?: "") }
    var municipio by remember { mutableStateOf(atual?.municipio ?: "") }
    var im by remember { mutableStateOf(atual?.inscricaoMunicipal ?: "") }
    var regime by remember { mutableStateOf(atual?.opSimples ?: 2.toUByte()) }
    var producao by remember { mutableStateOf(atual?.producao ?: false) }
    var serie by remember { mutableStateOf(atual?.serie ?: "1") }
    var proximo by remember { mutableStateOf((atual?.proximoNumero ?: 1uL).toString()) }
    var confirmarProducao by remember { mutableStateOf(false) }
    var falhaTexto by remember { mutableStateOf<String?>(null) }

    val falhaGenerica = stringResource(R.string.falha_generica)
    val cnpjOk = cnpj.length == 14 && cnpjValido(cnpj)
    Campo(
        cnpj, { cnpj = it.filter(Char::isLetterOrDigit).uppercase().take(14) }, stringResource(R.string.cnpj),
        stringResource(if (cnpj.length == 14 && !cnpjOk) R.string.cnpj_errado else R.string.cnpj_ajuda),
        erro = cnpj.length == 14 && !cnpjOk,
    )
    Campo(nome, { nome = it.take(150) }, stringResource(R.string.razao_social))
    Campo(
        municipio, { municipio = it.filter(Char::isDigit).take(7) }, stringResource(R.string.municipio),
        stringResource(R.string.municipio_ajuda), numerico = true,
    )
    Campo(im, { im = it.take(15) }, stringResource(R.string.inscricao_municipal), stringResource(R.string.inscricao_municipal_ajuda))
    Text(stringResource(R.string.regime), style = MaterialTheme.typography.titleSmall)
    listOf(2 to R.string.regime_mei, 3 to R.string.regime_simples, 1 to R.string.regime_nao_optante).forEach { (codigo, rotulo) ->
        Row(
            Modifier
                .fillMaxWidth()
                .selectable(selected = regime.toInt() == codigo, onClick = { regime = codigo.toUByte() }),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            RadioButton(selected = regime.toInt() == codigo, onClick = { regime = codigo.toUByte() })
            Text(stringResource(rotulo))
        }
    }
    Text(stringResource(R.string.ambiente), style = MaterialTheme.typography.titleSmall)
    Row(Modifier.selectable(selected = !producao, onClick = { producao = false }), verticalAlignment = Alignment.CenterVertically) {
        RadioButton(selected = !producao, onClick = { producao = false })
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
                TextButton(onClick = { producao = true; confirmarProducao = false }) {
                    Text(stringResource(R.string.producao_confirmar_sim))
                }
            },
            dismissButton = {
                TextButton(onClick = { confirmarProducao = false }) { Text(stringResource(R.string.producao_confirmar_nao)) }
            },
        )
    }
    Text(stringResource(R.string.numeracao), style = MaterialTheme.typography.titleSmall)
    Campo(serie, { serie = it.filter(Char::isDigit).take(5) }, stringResource(R.string.serie), stringResource(R.string.serie_ajuda), numerico = true)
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
                    Empresa(cnpj, nome, im, municipio, regime, producao, serie, proximo.toULongOrNull() ?: 1uL),
                )
                voltar()
                null
            } catch (e: Exception) {
                mensagem(e, falhaGenerica)
            }
        },
        enabled = cnpjOk && nome.isNotBlank() && municipio.length == 7,
        modifier = Modifier.fillMaxWidth(),
    ) { Text(stringResource(R.string.salvar)) }
}

@Composable
private fun TelaCertificado(motor: Motor, senhas: Senhas) {
    val contexto = LocalContext.current
    val escopo = rememberCoroutineScope()
    var arquivo by remember { mutableStateOf<Uri?>(null) }
    var senha by remember { mutableStateOf("") }
    var guardar by remember { mutableStateOf(true) }
    var resumo by remember { mutableStateOf<ResumoCertificado?>(null) }
    var falhaTexto by remember { mutableStateOf<String?>(null) }
    var conexao by remember { mutableStateOf<Pair<String, Boolean>?>(null) }
    var ocupado by remember { mutableStateOf(false) }
    val escolher = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
        if (uri != null) arquivo = uri
    }

    val falhaGenerica = stringResource(R.string.falha_generica)
    val guardeAntes = stringResource(R.string.certificado_guarde_antes)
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
    OutlinedButton(onClick = { escolher.launch(arrayOf("*/*")) }, modifier = Modifier.fillMaxWidth()) {
        Text(stringResource(if (arquivo == null) R.string.certificado_escolher else R.string.certificado_trocar))
    }
    if (arquivo == null) {
        Text(
            stringResource(R.string.certificado_dica_toque),
            style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
    }
    OutlinedTextField(
        value = senha,
        onValueChange = { senha = it },
        label = { Text(stringResource(R.string.certificado_senha)) },
        singleLine = true,
        visualTransformation = PasswordVisualTransformation(),
        keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Password),
        modifier = Modifier.fillMaxWidth(),
    )
    Row(verticalAlignment = Alignment.CenterVertically) {
        Checkbox(checked = guardar, onCheckedChange = { guardar = it })
        Text(stringResource(R.string.certificado_guardar_senha))
    }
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
                    if (guardar) senhas.guardar(senha) else senhas.apagar()
                    senha = ""
                }.onFailure { falhaTexto = mensagem(it, falhaGenerica) }
                ocupado = false
            }
        },
        modifier = Modifier.fillMaxWidth(),
    ) { Text(stringResource(if (arquivo != null) R.string.certificado_importar else R.string.certificado_conferir)) }

    if (motor.temCertificado()) {
        OutlinedButton(
            enabled = !ocupado,
            onClick = {
                val s = senhas.ler()
                if (s == null) {
                    falhaTexto = guardeAntes
                    return@OutlinedButton
                }
                ocupado = true
                conexao = null
                escopo.launch {
                    val r = withContext(Dispatchers.IO) { runCatching { motor.testarConexao(s) } }
                    conexao = r.fold({ it to true }, { mensagem(it, falhaGenerica) to false })
                    ocupado = false
                }
            },
            modifier = Modifier.fillMaxWidth(),
        ) { Text(stringResource(R.string.certificado_testar)) }
        conexao?.let { (texto, ok) -> Aviso(texto, !ok) }
    }
    if (ocupado) CircularProgressIndicator()
}

/** Mostra o certificado ja importado, com a senha guardada, ao abrir a tela. */
@Composable
private fun LaunchedResumo(motor: Motor, senhas: Senhas, mostrar: (ResumoCertificado) -> Unit) {
    androidx.compose.runtime.LaunchedEffect(Unit) {
        val s = senhas.ler() ?: return@LaunchedEffect
        if (!motor.temCertificado()) return@LaunchedEffect
        withContext(Dispatchers.IO) { runCatching { motor.certificado(s) } }.onSuccess(mostrar)
    }
}

@Composable
private fun TelaEmitir(motor: Motor, senhas: Senhas) {
    val contexto = LocalContext.current
    val escopo = rememberCoroutineScope()
    var documento by remember { mutableStateOf("") }
    var nome by remember { mutableStateOf("") }
    var codigo by remember { mutableStateOf("") }
    var descricao by remember { mutableStateOf("") }
    var valor by remember { mutableStateOf("") }
    var ocupado by remember { mutableStateOf(false) }
    var resultado by remember { mutableStateOf<Pair<String, Boolean>?>(null) }
    var confirmar by remember { mutableStateOf(false) }
    val producao = remember { runCatching { motor.empresa().producao }.getOrDefault(false) }

    Aviso(stringResource(if (producao) R.string.emitir_aviso_producao else R.string.emitir_aviso_teste), producao)
    val docOk = when (documento.length) {
        0 -> true
        11 -> cpfValido(documento)
        14 -> cnpjValido(documento)
        else -> false
    }
    Text(stringResource(R.string.tomador), style = MaterialTheme.typography.titleSmall)
    Campo(
        documento, { documento = it.filter(Char::isLetterOrDigit).uppercase().take(14) }, stringResource(R.string.cpf_cnpj),
        stringResource(if (!docOk) R.string.documento_invalido else R.string.documento_ajuda),
        erro = !docOk,
    )
    Campo(nome, { nome = it.take(150) }, stringResource(R.string.nome_cliente))
    Text(stringResource(R.string.servico), style = MaterialTheme.typography.titleSmall)
    Campo(
        codigo, { codigo = it.filter(Char::isDigit).take(6) }, stringResource(R.string.codigo_servico),
        stringResource(R.string.codigo_servico_ajuda), numerico = true,
    )
    Campo(descricao, { descricao = it.take(2000) }, stringResource(R.string.descricao_servico))
    Campo(
        valor, { valor = it.filter { c -> c.isDigit() || c == ',' || c == '.' }.take(15) }, stringResource(R.string.valor),
        stringResource(R.string.valor_ajuda), numerico = true,
    )
    val pronto = docOk && (documento.isEmpty() || nome.isNotBlank()) && codigo.length == 6 &&
        descricao.isNotBlank() && valor.isNotBlank()
    Button(
        enabled = pronto && !ocupado,
        onClick = { confirmar = true },
        modifier = Modifier.fillMaxWidth(),
    ) { Text(stringResource(R.string.emitir)) }
    if (confirmar) {
        AlertDialog(
            onDismissRequest = { confirmar = false },
            title = { Text(stringResource(R.string.emitir_confirmar_titulo)) },
            text = {
                val para = if (nome.isBlank()) stringResource(R.string.cliente_nao_identificado) else nome
                Text(stringResource(R.string.emitir_confirmar_texto, valor, para))
            },
            confirmButton = {
                TextButton(onClick = {
                    confirmar = false
                    val s = senhas.ler()
                    if (s == null) {
                        resultado = contexto.getString(R.string.emitir_sem_senha) to false
                        return@TextButton
                    }
                    ocupado = true
                    resultado = null
                    escopo.launch {
                        val r = withContext(Dispatchers.IO) {
                            runCatching { motor.emitir(s, PedidoServico(documento, nome, codigo, descricao, valor)) }
                        }
                        resultado = r.fold(
                            { e ->
                                buildString {
                                    append(contexto.getString(R.string.nota_autorizada))
                                    if (e.numero.isNotEmpty()) append("\n" + contexto.getString(R.string.nota_numero, e.numero))
                                    append("\n" + contexto.getString(R.string.nota_chave, e.chave))
                                    if (e.resumo.isNotBlank()) append("\n${e.resumo}")
                                } to true
                            },
                            { mensagem(it, contexto.getString(R.string.falha_generica)) to false },
                        )
                        ocupado = false
                    }
                }) { Text(stringResource(R.string.emitir)) }
            },
            dismissButton = { TextButton(onClick = { confirmar = false }) { Text(stringResource(R.string.revisar)) } },
        )
    }
    if (ocupado) {
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
            CircularProgressIndicator()
            Text(stringResource(R.string.emitir_enviando))
        }
    }
    resultado?.let { (texto, ok) -> Aviso(texto, !ok) }
}
