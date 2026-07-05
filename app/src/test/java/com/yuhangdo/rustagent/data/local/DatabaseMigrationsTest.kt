package com.yuhangdo.rustagent.data.local

import com.google.common.truth.Truth.assertThat
import org.junit.Test

class DatabaseMigrationsTest {
    @Test
    fun `all historical database versions have an explicit path to v4`() {
        assertThat(
            ALL_DATABASE_MIGRATIONS.map { migration ->
                migration.startVersion to migration.endVersion
            },
        ).containsExactly(
            1 to 2,
            2 to 3,
            3 to 4,
        ).inOrder()
    }
}
