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

/** O pedido e' o desta nota de todo mes? O valor fica de fora: pode mudar a cada mes. */
internal fun NotaMensal.mesmaNota(p: PedidoServico): Boolean = tomadorDocumento == p.tomadorDocumento &&
    tomadorNome == p.tomadorNome && codigoServico == p.codigoServico && descricao == p.descricao

/**
 * A nota de todo mes: guarda so' o apelido e a rele em `mensais`. A que ficou feita enquanto o app estava fechado nao
 * volta (nao ha mais o que marcar).
 */
internal fun guardaMensal(mensais: () -> List<NotaMensal>): Saver<NotaMensal?, ArrayList<String>> =
    guardaTextos({ listOf(it.apelido) }, { l -> mensais().firstOrNull { it.apelido == l[0] && !it.feita } })
