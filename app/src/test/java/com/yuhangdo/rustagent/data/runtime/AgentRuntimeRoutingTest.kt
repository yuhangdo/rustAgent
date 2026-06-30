package com.yuhangdo.rustagent.data.runtime

import com.google.common.truth.Truth.assertThat
import com.yuhangdo.rustagent.model.ProviderType
import org.junit.Test

class AgentRuntimeRoutingTest {
    @Test
    fun everyRealProviderUsesEmbeddedRustAgent() {
        ProviderType.entries.forEach { provider ->
            val expected = if (provider == ProviderType.FAKE) RuntimeRoute.FAKE else RuntimeRoute.EMBEDDED_RUST
            assertThat(runtimeRouteFor(provider)).isEqualTo(expected)
        }
    }
}
