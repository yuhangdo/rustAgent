package com.yuhangdo.rustagent.feature.chat

import com.google.common.truth.Truth.assertThat
import com.yuhangdo.rustagent.model.MessageRole
import org.junit.Test

class ChatReducerTest {
    @Test
    fun approvalMutationShowsAndClearsApprovalSheet() {
        val reducer = ChatReducer()
        val approval = com.yuhangdo.rustagent.model.ToolApproval(
            approvalId = "approval-1",
            runId = "run-1",
            toolCallId = "call-1",
            toolName = "file_write",
            access = "write",
            paths = listOf("/workspace/file.txt"),
            command = null,
            destination = null,
            inputPreview = "file.txt",
        )
        val shown = reducer.reduce(
            ChatContract.State(),
            ChatContract.Mutation.PendingApprovalChanged(approval),
        )
        assertThat(shown.pendingApproval).isEqualTo(approval)
        val cleared = reducer.reduce(
            shown,
            ChatContract.Mutation.PendingApprovalChanged(null),
        )
        assertThat(cleared.pendingApproval).isNull()
    }

    @Test
    fun toolResultsAreDeduplicatedByCallId() {
        val reducer = ChatReducer()
        val first = com.yuhangdo.rustagent.model.ToolResultPresentation(
            runId = "run-1",
            toolCallId = "call-1",
            toolName = "search",
            outputPreview = "first",
            renderKind = "search",
            artifacts = emptyList(),
        )
        val second = first.copy(outputPreview = "updated")
        val state = reducer.reduce(
            reducer.reduce(ChatContract.State(), ChatContract.Mutation.ToolResultAdded(first)),
            ChatContract.Mutation.ToolResultAdded(second),
        )
        assertThat(state.toolResults).containsExactly(second)
    }
    private val reducer = ChatReducer()

    @Test
    fun reduce_snapshotLoaded_updatesMessagesAndSessionMetadata() {
        val initial = ChatContract.State()

        val reduced = reducer.reduce(
            previous = initial,
            mutation = ChatContract.Mutation.SnapshotLoaded(
                sessionId = "session-1",
                sessionTitle = "Build android-v1",
                messages = listOf(
                    ChatMessagePresentation(
                        id = "msg-1",
                        role = MessageRole.USER,
                        answerContent = "Build android-v1",
                        reasoningPreview = "",
                    ),
                ),
                providerTypeLabel = "Fake Provider",
                activeRunCount = 1,
            ),
        )

        assertThat(reduced.sessionId).isEqualTo("session-1")
        assertThat(reduced.sessionTitle).isEqualTo("Build android-v1")
        assertThat(reduced.messages).hasSize(1)
        assertThat(reduced.activeRunCount).isEqualTo(1)
    }
}
