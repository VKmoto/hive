package com.hive.messenger.ui.components

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.hive.messenger.R
import com.hive.messenger.transport.TransportMode
import com.hive.messenger.transport.TransportStatus

/**
 * Живой индикатор и ручной выбор транспорта. Точка означает реальную
 * доступность: Mesh = BLE или Wi-Fi Direct запущены, Internet = WSS прошёл
 * TLS и challenge-response. Auto показывает доступность любого транспорта.
 */
@Composable
fun TransportModeSelector(
    selected: TransportMode,
    status: TransportStatus,
    onSelect: (TransportMode) -> Unit,
    modifier: Modifier = Modifier,
) {
    Surface(
        modifier = modifier
            .fillMaxWidth()
            .padding(horizontal = 16.dp, vertical = 4.dp),
        shape = RoundedCornerShape(14.dp),
        color = MaterialTheme.colorScheme.surfaceContainerLow,
        border = BorderStroke(
            1.dp,
            MaterialTheme.colorScheme.outlineVariant.copy(alpha = 0.72f),
        ),
    ) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .padding(3.dp)
                .selectableGroup(),
            horizontalArrangement = Arrangement.spacedBy(2.dp),
        ) {
            TransportSegment(
                modifier = Modifier.weight(1f),
                label = stringResource(R.string.transport_mode_auto),
                selected = selected == TransportMode.AUTO,
                available = status.anyAvailable,
                availabilityDescription = stringResource(
                    if (status.anyAvailable) {
                        R.string.transport_available
                    } else {
                        R.string.transport_unavailable
                    },
                ),
                onClick = { onSelect(TransportMode.AUTO) },
            )
            TransportSegment(
                modifier = Modifier.weight(1f),
                label = stringResource(R.string.transport_mode_mesh),
                selected = selected == TransportMode.MESH,
                available = status.meshAvailable,
                availabilityDescription = stringResource(
                    if (status.meshAvailable) {
                        R.string.transport_mesh_available
                    } else {
                        R.string.transport_mesh_unavailable
                    },
                ),
                onClick = { onSelect(TransportMode.MESH) },
            )
            TransportSegment(
                modifier = Modifier.weight(1f),
                label = stringResource(R.string.transport_mode_internet),
                selected = selected == TransportMode.INTERNET,
                available = status.internetAvailable,
                availabilityDescription = stringResource(
                    if (status.internetAvailable) {
                        R.string.transport_internet_available
                    } else {
                        R.string.transport_internet_unavailable
                    },
                ),
                onClick = { onSelect(TransportMode.INTERNET) },
            )
        }
    }
}

@Composable
private fun TransportSegment(
    modifier: Modifier,
    label: String,
    selected: Boolean,
    available: Boolean,
    availabilityDescription: String,
    onClick: () -> Unit,
) {
    val contentColor = if (selected) {
        MaterialTheme.colorScheme.onPrimaryContainer
    } else {
        MaterialTheme.colorScheme.onSurfaceVariant
    }
    val dotColor = if (available) {
        MaterialTheme.colorScheme.tertiary
    } else {
        MaterialTheme.colorScheme.outlineVariant
    }
    Row(
        modifier = modifier
            .heightIn(min = 40.dp)
            .clip(RoundedCornerShape(10.dp))
            .background(
                if (selected) MaterialTheme.colorScheme.primaryContainer else Color.Transparent,
            )
            .selectable(selected = selected, role = Role.Tab, onClick = onClick)
            .padding(horizontal = 8.dp),
        horizontalArrangement = Arrangement.Center,
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Box(
            modifier = Modifier
                .size(6.dp)
                .clip(CircleShape)
                .background(dotColor)
                .semantics { contentDescription = availabilityDescription },
        )
        Spacer(modifier = Modifier.width(6.dp))
        Text(
            text = label,
            style = MaterialTheme.typography.labelSmall.copy(
                fontWeight = FontWeight.SemiBold,
                letterSpacing = 0.35.sp,
            ),
            color = contentColor,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
    }
}
