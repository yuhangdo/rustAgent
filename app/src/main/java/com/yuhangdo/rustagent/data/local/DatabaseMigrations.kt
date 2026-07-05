package com.yuhangdo.rustagent.data.local

import androidx.room.migration.Migration
import androidx.sqlite.db.SupportSQLiteDatabase

val MIGRATION_1_2 = object : Migration(1, 2) {
    override fun migrate(database: SupportSQLiteDatabase) {
        database.execSQL(
            "ALTER TABLE `app_settings` ADD COLUMN `fakeScenario` TEXT NOT NULL DEFAULT 'SUCCESS_WITH_REASONING'",
        )
        database.execSQL(
            """
            CREATE TABLE IF NOT EXISTS `agent_runs` (
                `id` TEXT NOT NULL,
                `sessionId` TEXT NOT NULL,
                `userMessageId` TEXT NOT NULL,
                `assistantMessageId` TEXT NOT NULL,
                `status` TEXT NOT NULL,
                `providerType` TEXT NOT NULL,
                `model` TEXT NOT NULL,
                `baseUrlSnapshot` TEXT NOT NULL,
                `startedAt` INTEGER NOT NULL,
                `completedAt` INTEGER,
                `durationMs` INTEGER,
                `errorSummary` TEXT,
                PRIMARY KEY(`id`),
                FOREIGN KEY(`sessionId`) REFERENCES `sessions`(`id`) ON UPDATE NO ACTION ON DELETE CASCADE
            )
            """.trimIndent(),
        )
        database.execSQL(
            """
            CREATE TABLE IF NOT EXISTS `run_events` (
                `id` TEXT NOT NULL,
                `runId` TEXT NOT NULL,
                `type` TEXT NOT NULL,
                `title` TEXT NOT NULL,
                `details` TEXT NOT NULL,
                `createdAt` INTEGER NOT NULL,
                `orderIndex` INTEGER NOT NULL,
                PRIMARY KEY(`id`),
                FOREIGN KEY(`runId`) REFERENCES `agent_runs`(`id`) ON UPDATE NO ACTION ON DELETE CASCADE
            )
            """.trimIndent(),
        )
        database.execSQL("CREATE INDEX IF NOT EXISTS `index_agent_runs_sessionId` ON `agent_runs` (`sessionId`)")
        database.execSQL("CREATE INDEX IF NOT EXISTS `index_agent_runs_userMessageId` ON `agent_runs` (`userMessageId`)")
        database.execSQL("CREATE INDEX IF NOT EXISTS `index_agent_runs_assistantMessageId` ON `agent_runs` (`assistantMessageId`)")
        database.execSQL("CREATE INDEX IF NOT EXISTS `index_run_events_runId` ON `run_events` (`runId`)")
    }
}

val MIGRATION_2_3 = object : Migration(2, 3) {
    override fun migrate(database: SupportSQLiteDatabase) {
        database.execSQL("ALTER TABLE `app_settings` ADD COLUMN `workspaceRoot` TEXT NOT NULL DEFAULT ''")
    }
}

val MIGRATION_3_4 = object : Migration(3, 4) {
    override fun migrate(database: SupportSQLiteDatabase) {
        database.execSQL("ALTER TABLE `app_settings` ADD COLUMN `mcpServersJson` TEXT NOT NULL DEFAULT '[]'")
    }
}

val ALL_DATABASE_MIGRATIONS: Array<Migration> = arrayOf(
    MIGRATION_1_2,
    MIGRATION_2_3,
    MIGRATION_3_4,
)
