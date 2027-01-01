// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

package io.github.admnwk.rustnf

import android.Manifest
import android.os.Build
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.KeyboardArrowRight
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.Checkbox
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import uniffi.rustnf_ffi.Motor
import uniffi.rustnf_ffi.NotaMensal
import uniffi.rustnf_ffi.PedidoServico
import uniffi.rustnf_ffi.codigoServico as codigoServicoNacional
import uniffi.rustnf_ffi.cnpjValido
import uniffi.rustnf_ffi.cpfValido
import uniffi.rustnf_ffi.procurarCodigosServico

/** `AAAA-MM` -> `MM/AAAA`; outro formato volta como veio. */
internal fun mesParaTela(m: String): String =
    if (m.length == 7 && m[4] == '-') "${m.substring(5)}/${m.substring(0, 4)}" else m

/** O que a nota mensal diz no mes: feita, devida (passou do dia) ou o dia do lembrete. */
@Composable
internal fun situacaoDaMensal(m: NotaMensal): String = when {
    m.feita -> stringResource(R.string.mensal_feita)
    m.devida -> stringResource(R.string.mensal_devida)
    else -> stringResource(R.string.mensal_lembrete, dataParaTela(m.lembrete))
}

/** O cartao da tela inicial: quantas notas de todo mes ja sairam neste mes e quais faltam. */
@Composable
internal fun CartaoMensais(motor: Motor, versaoEstado: Int, abrir: () -> Unit) {
    val lida = remember(versaoEstado) { runCatching { motor.mensais() } }
    // sem ler o cadastro, "nenhuma nota de todo mes" seria mentira
    lida.exceptionOrNull()?.let { Aviso(mensagem(it, stringResource(R.string.falha_generica)), true) }
    // CALADO-OK: a falha aparece no aviso da linha acima
    val lista = lida.getOrDefault(emptyList())
    val devidas = lista.filter { it.devida }
    val cores = MaterialTheme.colorScheme
    Card(
        colors = if (devidas.isNotEmpty()) {
            CardDefaults.cardColors(containerColor = cores.secondaryContainer, contentColor = cores.onSecondaryContainer)
        } else {
            CardDefaults.cardColors()
        },
        modifier = Modifier
            .fillMaxWidth()
            .clickable(onClick = abrir),
    ) {
        Row(Modifier.padding(16.dp), verticalAlignment = Alignment.CenterVertically) {
            Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                Text(stringResource(R.string.mensais_titulo), style = MaterialTheme.typography.titleMedium)
                Text(
                    when {
                        // o erro ja' esta' no aviso acima: sem ler, nao se diz que nao ha' nenhuma
                        lida.isFailure -> stringResource(R.string.mensais_nao_lidas)
                        lista.isEmpty() -> stringResource(R.string.mensais_nenhuma)
                        devidas.isEmpty() -> stringResource(R.string.mensais_em_dia, lista.count { it.feita }, lista.size)
                        else -> stringResource(
                            R.string.mensais_faltam,
                            devidas.joinToString(", ") { it.tomadorNome.ifBlank { it.apelido } },
                        )
                    },
                    style = MaterialTheme.typography.bodyMedium,
                )
            }
            Icon(Icons.AutoMirrored.Filled.KeyboardArrowRight, contentDescription = null)
        }
    }
}

/** Os campos do formulario de uma nota mensal. */
internal data class FormMensal(
    val apelidoAntigo: String = "",
    val apelido: String = "",
    val documento: String = "",
    val nome: String = "",
    val codigo: String = "",
    val descricao: String = "",
    val valor: String = "",
    val dia: String = "",
    /** `null` = a nota de todo mes e' de antes deste campo, e ninguem respondeu ainda. */
    val issRetido: Boolean? = false,
) {
    companion object {
        fun de(m: NotaMensal) = FormMensal(
            m.apelido, m.apelido, m.tomadorDocumento, m.tomadorNome, m.codigoServico, m.descricao,
            Mascaras.limparValor(m.valor), m.dia.toString(), m.issRetido,
        )

        fun de(p: PedidoServico) = FormMensal(
            apelido = p.tomadorNome.ifBlank { p.descricao }.take(40).trim(),
            documento = p.tomadorDocumento,
            nome = p.tomadorNome,
            codigo = p.codigoServico,
            descricao = p.descricao,
            valor = Mascaras.limparValor(p.valor),
            issRetido = p.issRetido,
        )

        val guarda = guardaTextos<FormMensal>(
            {
                listOf(
                    it.apelidoAntigo, it.apelido, it.documento, it.nome, it.codigo, it.descricao, it.valor, it.dia,
                    it.issRetido.toString(),
                )
            },
            { FormMensal(it[0], it[1], it[2], it[3], it[4], it[5], it[6], it[7], it.getOrNull(8)?.toBooleanStrictOrNull()) },
        )
    }
}

/**
 * As notas de todo mes: a lista do mes (feita, devida ou o dia do lembrete), a nova e a edicao. `semente`: os dados
 * de uma nota emitida para comecar uma nova ("Repetir todo mes"). `emitir` abre a tela Emitir com a nota mensal.
 */
@Composable
internal fun TelaMensais(motor: Motor, semente: PedidoServico?, emitir: (NotaMensal) -> Unit) {
    val contexto = LocalContext.current
    val generico = stringResource(R.string.falha_generica)
    var versao by remember { mutableIntStateOf(0) }
    var lista by remember { mutableStateOf<List<NotaMensal>>(emptyList()) }
    var erro by remember { mutableStateOf<String?>(null) }
    // o de marcar ou apagar: a lista relida logo depois apagava o motivo da tela
    var erroDaAcao by remember { mutableStateOf<String?>(null) }
    var form by rememberSaveable(stateSaver = FormMensal.guarda) { mutableStateOf(semente?.let { FormMensal.de(it) }) }
    var aberta by remember { mutableStateOf<NotaMensal?>(null) }
    var paraApagar by remember { mutableStateOf<NotaMensal?>(null) }
    var paraMarcar by remember { mutableStateOf<NotaMensal?>(null) }
    var podeAvisar by remember { mutableStateOf(Lembrete.podeAvisar(contexto)) }
    val pedirPermissao = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) {
        podeAvisar = Lembrete.podeAvisar(contexto)
    }
    LaunchedEffect(versao) {
        withContext(Dispatchers.IO) { runCatching { motor.mensais() } }
            .onSuccess { lista = it; erro = null }
            .onFailure { erro = mensagem(it, generico) }
    }

    Text(stringResource(R.string.mensais_explica), style = MaterialTheme.typography.bodyMedium)
    if (lista.isNotEmpty() && !podeAvisar) {
        Aviso(stringResource(R.string.mensais_sem_aviso), true)
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            BotaoContornado(
                onClick = { pedirPermissao.launch(Manifest.permission.POST_NOTIFICATIONS) },
                modifier = Modifier.fillMaxWidth(),
            ) { Text(stringResource(R.string.mensais_permitir_aviso)) }
        }
    }
    erro?.let { Aviso(it, true) }
    erroDaAcao?.let { Aviso(it, true) }
    lista.forEach { m ->
        val cores = MaterialTheme.colorScheme
        Card(
            colors = when {
                m.devida -> CardDefaults.cardColors(containerColor = cores.secondaryContainer, contentColor = cores.onSecondaryContainer)
                m.feita -> CardDefaults.cardColors(containerColor = cores.tertiaryContainer, contentColor = cores.onTertiaryContainer)
                else -> CardDefaults.cardColors()
            },
            modifier = Modifier
                .fillMaxWidth()
                .clickable { aberta = m },
        ) {
            Column(Modifier.padding(14.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                Text(m.tomadorNome.ifBlank { m.apelido }, style = MaterialTheme.typography.titleMedium)
                Text(
                    if (m.valor.isEmpty()) {
                        stringResource(R.string.mensal_linha_sem_valor, m.descricao, m.dia.toInt())
                    } else {
                        stringResource(
                            R.string.mensal_linha, m.descricao,
                            Mascaras.valorCompleto(Mascaras.limparValor(m.valor)), m.dia.toInt(),
                        )
                    },
                    style = MaterialTheme.typography.bodyMedium,
                )
                Text(situacaoDaMensal(m), style = MaterialTheme.typography.labelLarge)
            }
        }
    }
    Button(onClick = { form = FormMensal() }, modifier = Modifier.fillMaxWidth()) {
        Text(stringResource(R.string.mensal_nova))
    }

    aberta?.let { m ->
        AlertDialog(
            onDismissRequest = { aberta = null },
            title = { Text(m.tomadorNome.ifBlank { m.apelido }) },
            text = {
                Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                    Text(situacaoDaMensal(m))
                    Button(
                        onClick = { aberta = null; emitir(m) },
                        modifier = Modifier.fillMaxWidth(),
                    ) { Text(stringResource(R.string.mensal_emitir)) }
                    if (!m.feita) {
                        BotaoContornado(
                            onClick = { aberta = null; paraMarcar = m },
                            modifier = Modifier.fillMaxWidth(),
                        ) { Text(stringResource(R.string.mensal_ja_fiz)) }
                    }
                    BotaoContornado(
                        onClick = { aberta = null; form = FormMensal.de(m) },
                        modifier = Modifier.fillMaxWidth(),
                    ) { Text(stringResource(R.string.mensal_editar)) }
                    BotaoContornado(
                        onClick = { aberta = null; paraApagar = m },
                        modifier = Modifier.fillMaxWidth(),
                    ) { Text(stringResource(R.string.mensal_apagar), color = MaterialTheme.colorScheme.error) }
                }
            },
            confirmButton = { BotaoDeTexto(onClick = { aberta = null }) { Text(stringResource(R.string.fechar)) } },
        )
    }
    paraMarcar?.let { m ->
        AlertDialog(
            onDismissRequest = { paraMarcar = null },
            title = { Text(stringResource(R.string.mensal_ja_fiz)) },
            text = { Text(stringResource(R.string.mensal_ja_fiz_texto, m.tomadorNome.ifBlank { m.apelido })) },
            confirmButton = {
                BotaoDeTexto(onClick = {
                    paraMarcar = null
                    runCatching { motor.marcarMensalFeita(m.apelido, "") }
                        .onSuccess { Lembrete.tirar(contexto, m.apelido); erroDaAcao = null }
                        .onFailure { erroDaAcao = mensagem(it, generico) }
                    versao++
                }) { Text(stringResource(R.string.mensal_ja_fiz)) }
            },
            dismissButton = { BotaoDeTexto(onClick = { paraMarcar = null }) { Text(stringResource(R.string.fechar)) } },
        )
    }
    paraApagar?.let { m ->
        AlertDialog(
            onDismissRequest = { paraApagar = null },
            title = { Text(stringResource(R.string.mensal_apagar)) },
            text = { Text(stringResource(R.string.mensal_apagar_texto, m.tomadorNome.ifBlank { m.apelido })) },
            confirmButton = {
                BotaoDeTexto(onClick = {
                    paraApagar = null
                    runCatching { motor.apagarMensal(m.apelido) }
                        .onSuccess { Lembrete.tirar(contexto, m.apelido); erroDaAcao = null }
                        .onFailure { erroDaAcao = mensagem(it, generico) }
                    versao++
                }) { Text(stringResource(R.string.mensal_apagar)) }
            },
            dismissButton = { BotaoDeTexto(onClick = { paraApagar = null }) { Text(stringResource(R.string.fechar)) } },
        )
    }
    form?.let { f ->
        DialogoMensal(motor, f, fechar = { form = null }) {
            form = null
            versao++
            Lembrete.agendar(contexto)
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU && !Lembrete.podeAvisar(contexto)) {
                pedirPermissao.launch(Manifest.permission.POST_NOTIFICATIONS)
            }
        }
    }
}

/** O formulario da nota mensal (nova ou edicao). `salvo` roda depois da gravacao. */
@Composable
private fun DialogoMensal(motor: Motor, inicial: FormMensal, fechar: () -> Unit, salvo: () -> Unit) {
    val generico = stringResource(R.string.falha_generica)
    // o que foi digitado volta se o Android encerrar o app em segundo plano
    var digitado by rememberSaveable(stateSaver = FormMensal.guarda) { mutableStateOf(inicial) }
    val f = digitado ?: inicial
    SegurarOAviso(f != inicial)
    var erro by remember { mutableStateOf<String?>(null) }
    var escolhendoCliente by remember { mutableStateOf(false) }
    var procurandoCodigo by remember { mutableStateOf(false) }
    val temClientes = remember { runCatching { motor.clientes("").isNotEmpty() }.getOrDefault(false) }
    // CALADO-OK: sem ler a empresa, a caixa do ISS aparece, e a biblioteca recusa a retencao do MEI ao emitir
    val mei = remember { runCatching { motor.empresa().opSimples.toInt() == 2 }.getOrDefault(false) }
    val docOk = when (f.documento.length) {
        0 -> true
        11 -> cpfValido(f.documento)
        14 -> cnpjValido(f.documento)
        else -> false
    }
    val codigoAchado = remember(f.codigo) { if (f.codigo.length == 6) codigoServicoNacional(f.codigo) else null }
    val dia = f.dia.toIntOrNull()
    val pronto = f.apelido.isNotBlank() && docOk && (f.documento.isEmpty() || f.nome.isNotBlank()) &&
        codigoAchado != null && f.descricao.isNotBlank() && dia != null && dia in 1..31 &&
        (mei || f.issRetido != true || f.documento.isNotEmpty()) &&
        (f.valor.isEmpty() || Mascaras.valorServe(f.valor))
    AlertDialog(
        // o toque fora (ou o voltar) nao joga fora o que foi digitado: com mudanca, so' o botao Fechar sai
        onDismissRequest = { if (f == inicial) fechar() },
        title = {
            Text(stringResource(if (inicial.apelidoAntigo.isEmpty()) R.string.mensal_nova else R.string.mensal_editar))
        },
        text = {
            Column(
                Modifier.verticalScroll(rememberScrollState()),
                verticalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                Campo(f.apelido, { digitado = f.copy(apelido = it.take(40)) }, stringResource(R.string.mensal_apelido),
                    stringResource(R.string.mensal_apelido_ajuda))
                if (temClientes) {
                    BotaoContornado(onClick = { escolhendoCliente = true }, modifier = Modifier.fillMaxWidth()) {
                        Text(stringResource(R.string.escolher_cliente))
                    }
                }
                Campo(
                    f.documento, { digitado = f.copy(documento = Mascaras.limparDocumento(it)) }, stringResource(R.string.cpf_cnpj),
                    stringResource(if (docOk) R.string.documento_ajuda else R.string.documento_invalido),
                    erro = !docOk, mascara = Mascara.DOCUMENTO,
                )
                Campo(f.nome, { digitado = f.copy(nome = it.take(150)) }, stringResource(R.string.nome_cliente))
                Campo(
                    f.codigo, { digitado = f.copy(codigo = it.filter(Char::isDigit).take(6)) }, stringResource(R.string.codigo_servico),
                    when {
                        codigoAchado != null -> codigoAchado.descricao
                        f.codigo.length == 6 -> stringResource(R.string.codigo_servico_nao_consta)
                        else -> stringResource(R.string.codigo_servico_ajuda)
                    },
                    numerico = true, erro = f.codigo.length == 6 && codigoAchado == null, mascara = Mascara.CODIGO_SERVICO,
                )
                BotaoContornado(onClick = { procurandoCodigo = true }, modifier = Modifier.fillMaxWidth()) {
                    Text(stringResource(R.string.codigo_servico_procurar))
                }
                Campo(f.descricao, { digitado = f.copy(descricao = it.take(2000)) }, stringResource(R.string.descricao_servico))
                Campo(
                    f.valor, { digitado = f.copy(valor = Mascaras.digitarValor(it)) }, stringResource(R.string.valor),
                    stringResource(R.string.mensal_valor_ajuda), mascara = Mascara.VALOR, teclado = KeyboardType.Decimal,
                    erro = f.valor.isNotEmpty() && !Mascaras.valorServe(f.valor),
                )
                Campo(
                    f.dia, { digitado = f.copy(dia = it.filter(Char::isDigit).take(2)) }, stringResource(R.string.mensal_dia),
                    stringResource(R.string.mensal_dia_ajuda), numerico = true,
                    erro = f.dia.isNotEmpty() && (dia == null || dia !in 1..31),
                )
                // MEI nao tem ISS retido (regra E0583 da Sefin)
                if (!mei) {
                    // o texto tambem marca, como na tela de emitir
                    Row(
                        Modifier
                            .fillMaxWidth()
                            .selectable(
                                selected = f.issRetido == true,
                                onClick = { digitado = f.copy(issRetido = f.issRetido != true) },
                            ),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Checkbox(checked = f.issRetido == true, onCheckedChange = { digitado = f.copy(issRetido = it) })
                        Column {
                            Text(stringResource(R.string.iss_retido))
                            if (f.issRetido == null) {
                                Text(stringResource(R.string.iss_retido_falta), style = MaterialTheme.typography.bodySmall)
                                BotaoDeTexto(onClick = { digitado = f.copy(issRetido = false) }) {
                                    Text(stringResource(R.string.iss_nao_retido))
                                }
                            }
                            if (f.issRetido == true && f.documento.isEmpty()) {
                                Text(
                                    stringResource(R.string.iss_retido_sem_cliente),
                                    style = MaterialTheme.typography.bodySmall,
                                )
                            }
                        }
                    }
                }
                erro?.let { Aviso(it, true) }
            }
        },
        confirmButton = {
            BotaoDeTexto(enabled = pronto, onClick = {
                runCatching {
                    motor.salvarMensal(
                        f.apelidoAntigo, f.apelido.trim(), f.documento, f.nome.trim(), f.codigo, f.descricao.trim(),
                        // CALADO-OK: sem dia o Salvar fica desligado (`pronto`)
                        Mascaras.limparValor(f.valor), (dia ?: 0).toUByte(), if (mei) false else f.issRetido,
                    )
                }.onSuccess { salvo() }.onFailure { erro = mensagem(it, generico) }
            }) { Text(stringResource(R.string.salvar)) }
        },
        dismissButton = { BotaoDeTexto(onClick = fechar) { Text(stringResource(R.string.fechar)) } },
    )
    if (escolhendoCliente) {
        EscolherSalvo(
            titulo = stringResource(R.string.escolher_cliente),
            buscar = { motor.clientes(it) },
            chave = { it.apelido },
            linha1 = { it.nome },
            linha2 = { documentoParaTela(it.documento) },
            escolher = { c ->
                digitado = f.copy(documento = c.documento, nome = c.nome, apelido = f.apelido.ifBlank { c.nome.take(40) })
                escolhendoCliente = false
            },
            fechar = { escolhendoCliente = false },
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
                digitado = f.copy(codigo = c.codigo)
                procurandoCodigo = false
            },
            fechar = { procurandoCodigo = false },
            dica = stringResource(R.string.codigo_servico_busca_dica),
        )
    }
}
