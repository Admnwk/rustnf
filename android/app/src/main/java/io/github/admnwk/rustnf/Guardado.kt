// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

package io.github.admnwk.rustnf

import androidx.compose.runtime.saveable.Saver
import uniffi.rustnf_ffi.NotaEmitida
import uniffi.rustnf_ffi.NotaMensal
import uniffi.rustnf_ffi.PedidoServico

// O que a tela guarda para o caso de o Android encerrar o app em segundo plano (o usuario sai para copiar o CNPJ do
// cliente e volta): a tela aberta, o que foi digitado e o desfecho do ultimo pedido. Vai no estado da Activity, que o
// sistema mantem em memoria. A SENHA DO CERTIFICADO NUNCA ENTRA AQUI.

/**
 * Guarda um valor que pode faltar como lista de textos. O nulo vira a lista vazia, e nao "nada guardado": sem isso a
 * volta usaria o valor inicial da tela, e a substituicao ja concluida reapareceria.
 */
internal fun <T : Any> guardaTextos(
    paraTextos: (T) -> List<String>,
    deTextos: (List<String>) -> T?,
): Saver<T?, ArrayList<String>> = Saver(
    save = { v -> ArrayList(v?.let(paraTextos) ?: emptyList()) },
    restore = { l -> if (l.isEmpty()) null else deTextos(l) },
)

/** Desiste da pendente que a pessoa viu, ou da que segue sem se ler; a que agora se le, ela ainda nao viu. */
internal fun podeDesistir(lida: Boolean, reler: () -> Any?): Boolean = lida || runCatching(reler).getOrNull() == null

/** A nota emitida que outra tela usa (repetir, substituir, cancelar): so' o que a identifica. */
internal data class NotaBase(val chave: String, val numero: String) {
    constructor(n: NotaEmitida) : this(n.chave, n.numero)

    companion object {
        val guarda = guardaTextos<NotaBase>({ listOf(it.chave, it.numero) }, { NotaBase(it[0], it[1]) })
    }
}

/** Como terminou a ultima tentativa na tela Emitir: o texto e, se autorizada, a nota para ver e enviar. */
internal data class Desfecho(val texto: String, val ok: Boolean, val chave: String = "", val numero: String = "") {
    companion object {
        val guarda = guardaTextos<Desfecho>(
            { listOf(it.texto, it.ok.toString(), it.chave, it.numero) },
            { Desfecho(it[0], it[1].toBoolean(), it[2], it[3]) },
        )
    }
}

/** `150`, `150,5` e `150,50` com os centavos, para comparar. */
private fun emReais(valor: String): String = Mascaras.valorCompleto(Mascaras.limparValor(valor))

/**
 * A nota de todo mes que o pedido `p`, emitido em `emissao` (`AAAA-MM-DD...`), e': a do mesmo mes, cliente, servico e
 * valor (a mensal sem valor aceita qualquer um). Na duvida, nenhuma: marcar a errada como feita esconderia uma nota por
 * fazer.
 */
internal fun mensalDoPedido(mensais: List<NotaMensal>, p: PedidoServico, emissao: String): NotaMensal? {
    val iguais = mensais.filter {
        emissao.startsWith(it.mes) && it.tomadorDocumento == p.tomadorDocumento && it.tomadorNome == p.tomadorNome &&
            it.codigoServico == p.codigoServico && it.descricao == p.descricao &&
            (it.valor.isEmpty() || emReais(it.valor) == emReais(p.valor))
    }
    return iguais.singleOrNull()?.takeIf { !it.feita }
}

/**
 * O que se emite ainda e' a nota de todo mes `m`: o mesmo cliente. Trocado o cliente na tela, a nota e' outra, e marcar a mensal
 * como feita esconderia a que falta.
 */
internal fun eDaMensal(m: NotaMensal, documento: String, nome: String): Boolean =
    m.tomadorDocumento == documento && (documento.isNotEmpty() || m.tomadorNome.trim() == nome.trim())

/**
 * A nota de todo mes, relida em `mensais` na volta: a que ficou feita (ou foi apagada) enquanto o app estava fechado nao
 * volta. Se a leitura falha (`null`), vale a copia guardada, para a nota autorizada ainda marcar a mensal.
 */
internal fun guardaMensal(mensais: () -> List<NotaMensal>?): Saver<NotaMensal?, ArrayList<String>> = guardaTextos(
    {
        listOf(
            it.apelido, it.tomadorDocumento, it.tomadorNome, it.codigoServico, it.descricao, it.valor, it.dia.toString(),
            it.mes, it.lembrete, it.feita.toString(), it.devida.toString(), it.issRetido.toString(),
        )
    },
    { l ->
        val lidas = mensais()
        if (lidas != null) {
            lidas.firstOrNull { it.apelido == l[0] && !it.feita }
        } else {
            NotaMensal(
                l[0], l[1], l[2], l[3], l[4], l[5], l[6].toUByte(), l[7], l[8], l[9].toBoolean(), l[10].toBoolean(),
                l.getOrNull(11)?.toBooleanStrictOrNull(),
            )
        }
    },
)
