// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

package io.github.admnwk.rustnf

import android.net.Uri
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.Checkbox
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.RadioButton
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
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
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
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
        enableEdgeToEdge()
        val motor = Motor.novo(filesDir.absolutePath)
        val senhas = Senhas(applicationContext)
        setContent {
            MaterialTheme(colorScheme = if (isSystemInDarkTheme()) darkColorScheme() else lightColorScheme()) {
                Surface(modifier = Modifier.fillMaxSize()) {
                    App(motor, senhas)
                }
            }
        }
    }
}

private enum class Tela { INICIO, EMPRESA, CERTIFICADO, EMITIR }

/** A mensagem de uma falha do motor, ou um texto generico para o que nao veio dele. */
private fun mensagem(e: Throwable): String = when (e) {
    is ErroMotor.Falha -> e.mensagem
    else -> "algo deu errado: tente de novo"
}

@Composable
private fun App(motor: Motor, senhas: Senhas) {
    var tela by remember { mutableStateOf(Tela.INICIO) }
    // muda a cada gravacao para a tela inicial reler o estado
    var versaoEstado by remember { mutableIntStateOf(0) }
    BackHandler(enabled = tela != Tela.INICIO) { tela = Tela.INICIO }
    val voltar = { versaoEstado++; tela = Tela.INICIO }
    Column(
        modifier = Modifier
            .fillMaxSize()
            .safeDrawingPadding()
            .verticalScroll(rememberScrollState())
            .padding(20.dp),
        verticalArrangement = Arrangement.spacedBy(14.dp),
    ) {
        when (tela) {
            Tela.INICIO -> Inicio(motor, senhas, versaoEstado) { tela = it }
            Tela.EMPRESA -> TelaEmpresa(motor, voltar)
            Tela.CERTIFICADO -> TelaCertificado(motor, senhas, voltar)
            Tela.EMITIR -> TelaEmitir(motor, senhas, voltar)
        }
    }
}

@Composable
private fun Passo(numero: Int, titulo: String, estado: String, pronto: Boolean, habilitado: Boolean, abrir: () -> Unit) {
    Card(
        modifier = Modifier
            .fillMaxWidth()
            .clickable(enabled = habilitado, onClick = abrir),
        colors = when {
            pronto -> CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.secondaryContainer)
            !habilitado -> CardDefaults.cardColors(
                containerColor = MaterialTheme.colorScheme.surfaceVariant.copy(alpha = 0.4f),
                contentColor = MaterialTheme.colorScheme.onSurface.copy(alpha = 0.45f),
            )
            else -> CardDefaults.cardColors()
        },
    ) {
        Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
            Text("$numero. $titulo", style = MaterialTheme.typography.titleMedium)
            Text(estado, style = MaterialTheme.typography.bodyMedium)
        }
    }
}

@Composable
private fun Inicio(motor: Motor, senhas: Senhas, versaoEstado: Int, ir: (Tela) -> Unit) {
    val empresa = remember(versaoEstado) { runCatching { motor.empresa() }.getOrNull() }
    val temCertificado = remember(versaoEstado) { motor.temCertificado() }
    val temSenha = remember(versaoEstado) { senhas.ler() != null }
    val empresaPronta = empresa != null && empresa.cnpj.isNotEmpty()
    Text("rustnf", style = MaterialTheme.typography.headlineMedium)
    Text(
        "Emissor de NFS-e no celular. Siga os passos na ordem.",
        style = MaterialTheme.typography.bodyMedium,
    )
    if (empresa != null && empresaPronta) {
        Text(
            if (empresa.producao) "Ambiente: PRODUCAO (nota com valor fiscal)" else "Ambiente: teste (producao restrita, sem valor fiscal)",
            style = MaterialTheme.typography.labelLarge,
            color = if (empresa.producao) MaterialTheme.colorScheme.error else MaterialTheme.colorScheme.primary,
        )
    }
    Passo(
        1, "Sua empresa",
        if (empresa != null && empresaPronta) "${empresa.nome} - CNPJ ${empresa.cnpj}" else "Informe CNPJ, nome e municipio",
        empresaPronta, true,
    ) { ir(Tela.EMPRESA) }
    Passo(
        2, "Certificado digital",
        when {
            !temCertificado -> "Importe o certificado A1 (.pfx)"
            !temSenha -> "Certificado importado; falta guardar a senha"
            else -> "Certificado pronto"
        },
        temCertificado && temSenha, true,
    ) { ir(Tela.CERTIFICADO) }
    Passo(
        3, "Emitir nota",
        if (empresaPronta && temCertificado && temSenha) "Preencha o servico e emita" else "Conclua os passos 1 e 2 primeiro",
        false, empresaPronta && temCertificado && temSenha,
    ) { ir(Tela.EMITIR) }
    Text("versao ${versao()}", style = MaterialTheme.typography.labelSmall)
}

@Composable
private fun Cabecalho(titulo: String, voltar: () -> Unit) {
    Row(verticalAlignment = Alignment.CenterVertically) {
        TextButton(onClick = voltar) { Text("< Voltar") }
        Text(titulo, style = MaterialTheme.typography.titleLarge)
    }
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

    Cabecalho("Sua empresa", voltar)
    val cnpjOk = cnpj.length == 14 && cnpjValido(cnpj)
    Campo(
        cnpj, { cnpj = it.filter(Char::isLetterOrDigit).uppercase().take(14) }, "CNPJ",
        if (cnpj.length == 14 && !cnpjOk) "CNPJ com digito errado" else "So' numeros (ou letras, no CNPJ novo)",
        erro = cnpj.length == 14 && !cnpjOk,
    )
    Campo(nome, { nome = it.take(150) }, "Razao social ou nome")
    Campo(
        municipio, { municipio = it.filter(Char::isDigit).take(7) }, "Municipio (codigo IBGE)",
        "7 digitos; ex.: Sao Paulo = 3550308", numerico = true,
    )
    Campo(im, { im = it.take(15) }, "Inscricao municipal", "Deixe em branco se nao tiver")
    Text("Regime", style = MaterialTheme.typography.titleSmall)
    listOf(2 to "MEI", 3 to "Simples Nacional (ME/EPP)", 1 to "Nao optante do Simples").forEach { (codigo, rotulo) ->
        Row(
            Modifier
                .fillMaxWidth()
                .selectable(selected = regime.toInt() == codigo, onClick = { regime = codigo.toUByte() }),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            RadioButton(selected = regime.toInt() == codigo, onClick = { regime = codigo.toUByte() })
            Text(rotulo)
        }
    }
    Text("Ambiente", style = MaterialTheme.typography.titleSmall)
    Row(Modifier.selectable(selected = !producao, onClick = { producao = false }), verticalAlignment = Alignment.CenterVertically) {
        RadioButton(selected = !producao, onClick = { producao = false })
        Text("Teste (producao restrita): a nota nao vale")
    }
    Row(Modifier.selectable(selected = producao, onClick = { confirmarProducao = true }), verticalAlignment = Alignment.CenterVertically) {
        RadioButton(selected = producao, onClick = { confirmarProducao = true })
        Text("Producao: a nota vale e vai para o seu cliente")
    }
    if (confirmarProducao) {
        AlertDialog(
            onDismissRequest = { confirmarProducao = false },
            title = { Text("Emitir valendo?") },
            text = { Text("Em producao cada nota emitida tem valor fiscal. Teste antes no ambiente de teste.") },
            confirmButton = { TextButton(onClick = { producao = true; confirmarProducao = false }) { Text("Sim, producao") } },
            dismissButton = { TextButton(onClick = { confirmarProducao = false }) { Text("Continuar no teste") } },
        )
    }
    Text("Numeracao das notas", style = MaterialTheme.typography.titleSmall)
    Campo(serie, { serie = it.filter(Char::isDigit).take(5) }, "Serie", "Normalmente 1", numerico = true)
    Campo(
        proximo, { proximo = it.filter(Char::isDigit).take(15) }, "Numero da proxima nota",
        "Ja emitia em outro lugar (como o emissor do governo)? Use o numero seguinte ao da ultima nota de la.",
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
                mensagem(e)
            }
        },
        enabled = cnpjOk && nome.isNotBlank() && municipio.length == 7,
        modifier = Modifier.fillMaxWidth(),
    ) { Text("Salvar") }
}

@Composable
private fun TelaCertificado(motor: Motor, senhas: Senhas, voltar: () -> Unit) {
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

    LaunchedResumo(motor, senhas) { resumo = it }

    Cabecalho("Certificado digital", voltar)
    Text(
        "Use o certificado A1 da empresa (arquivo .pfx ou .p12). Ele fica guardado so' neste aparelho, " +
            "na area privada do app; a senha fica cifrada pelo cofre do Android.",
        style = MaterialTheme.typography.bodyMedium,
    )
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
        Text(if (arquivo == null) "Escolher o arquivo do certificado" else "Arquivo escolhido (trocar)")
    }
    if (arquivo == null) {
        Text(
            "Na lista de arquivos, toque e SEGURE o certificado e depois toque em Selecionar. " +
                "Um toque simples pode abrir o instalador de certificados do Android, que nao serve aqui.",
            style = MaterialTheme.typography.bodySmall,
        )
    }
    OutlinedTextField(
        value = senha,
        onValueChange = { senha = it },
        label = { Text("Senha do certificado") },
        singleLine = true,
        visualTransformation = PasswordVisualTransformation(),
        keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Password),
        modifier = Modifier.fillMaxWidth(),
    )
    Row(verticalAlignment = Alignment.CenterVertically) {
        Checkbox(checked = guardar, onCheckedChange = { guardar = it })
        Text("Guardar a senha neste aparelho")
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
                }.onFailure { falhaTexto = mensagem(it) }
                ocupado = false
            }
        },
        modifier = Modifier.fillMaxWidth(),
    ) { Text(if (arquivo != null) "Importar certificado" else "Conferir a senha") }

    if (motor.temCertificado()) {
        OutlinedButton(
            enabled = !ocupado,
            onClick = {
                val s = senhas.ler()
                if (s == null) {
                    falhaTexto = "Guarde a senha primeiro (campo acima)."
                    return@OutlinedButton
                }
                ocupado = true
                conexao = null
                escopo.launch {
                    val r = withContext(Dispatchers.IO) { runCatching { motor.testarConexao(s) } }
                    conexao = r.fold({ it to true }, { mensagem(it) to false })
                    ocupado = false
                }
            },
            modifier = Modifier.fillMaxWidth(),
        ) { Text("Testar conexao com a Receita") }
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
private fun TelaEmitir(motor: Motor, senhas: Senhas, voltar: () -> Unit) {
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

    Cabecalho("Emitir nota", voltar)
    Aviso(
        if (producao) "PRODUCAO: esta nota tera valor fiscal." else "Teste: esta nota nao tem valor fiscal.",
        producao,
    )
    val docOk = when (documento.length) {
        0 -> true
        11 -> cpfValido(documento)
        14 -> cnpjValido(documento)
        else -> false
    }
    Text("Cliente (tomador)", style = MaterialTheme.typography.titleSmall)
    Campo(
        documento, { documento = it.filter(Char::isLetterOrDigit).uppercase().take(14) }, "CPF ou CNPJ",
        if (!docOk) "Documento invalido" else "Deixe em branco se o cliente nao quis se identificar",
        erro = !docOk,
    )
    Campo(nome, { nome = it.take(150) }, "Nome do cliente")
    Text("Servico", style = MaterialTheme.typography.titleSmall)
    Campo(
        codigo, { codigo = it.filter(Char::isDigit).take(6) }, "Codigo do servico",
        "6 digitos da lista nacional (ex.: 140101)", numerico = true,
    )
    Campo(descricao, { descricao = it.take(2000) }, "O que foi feito")
    Campo(
        valor, { valor = it.filter { c -> c.isDigit() || c == ',' || c == '.' }.take(15) }, "Valor (R$)",
        "Ex.: 150,00", numerico = true,
    )
    val pronto = docOk && (documento.isEmpty() || nome.isNotBlank()) && codigo.length == 6 &&
        descricao.isNotBlank() && valor.isNotBlank()
    Button(
        enabled = pronto && !ocupado,
        onClick = { confirmar = true },
        modifier = Modifier.fillMaxWidth(),
    ) { Text("Emitir") }
    if (confirmar) {
        AlertDialog(
            onDismissRequest = { confirmar = false },
            title = { Text("Emitir a nota?") },
            text = { Text("Servico de R$ $valor para ${if (nome.isBlank()) "cliente nao identificado" else nome}.") },
            confirmButton = {
                TextButton(onClick = {
                    confirmar = false
                    val s = senhas.ler()
                    if (s == null) {
                        resultado = "A senha do certificado nao esta guardada: volte ao passo 2." to false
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
                                    append("Nota autorizada.")
                                    if (e.numero.isNotEmpty()) append("\nNumero: ${e.numero}")
                                    append("\nChave: ${e.chave}")
                                    if (e.resumo.isNotBlank()) append("\n${e.resumo}")
                                } to true
                            },
                            { mensagem(it) to false },
                        )
                        ocupado = false
                    }
                }) { Text("Emitir") }
            },
            dismissButton = { TextButton(onClick = { confirmar = false }) { Text("Revisar") } },
        )
    }
    if (ocupado) {
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
            CircularProgressIndicator()
            Text("Enviando para a Receita...")
        }
    }
    resultado?.let { (texto, ok) -> Aviso(texto, !ok) }
}
