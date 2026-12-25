package com.hive.messenger.ui.components

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Offset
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
import com.hive.messenger.ui.theme.RoySignalCyan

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
    onDarkBackdrop: Boolean = false,
) {
    Row(
        modifier = modifier
            .fillMaxWidth()
            .padding(horizontal = 16.dp, vertical = 2.dp)
            .selectableGroup(),
        horizontalArrangement = Arrangement.Center,
        verticalAlignment = Alignment.CenterVertically,
    ) {
        TransportSegment(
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
            onDarkBackdrop = onDarkBackdrop,
            onClick = { onSelect(TransportMode.AUTO) },
        )
        TransportSlash(onDarkBackdrop)
        TransportSegment(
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
            onDarkBackdrop = onDarkBackdrop,
            onClick = { onSelect(TransportMode.MESH) },
        )
        TransportSlash(onDarkBackdrop)
        TransportSegment(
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
            onDarkBackdrop = onDarkBackdrop,
            onClick = { onSelect(TransportMode.INTERNET) },
        )
    }
}

@Composable
private fun TransportSlash(onDarkBackdrop: Boolean) {
    Text(
        text = "/",
        style = MaterialTheme.typography.labelSmall,
        color = if (onDarkBackdrop) {
            Color.White.copy(alpha = 0.34f)
        } else {
            MaterialTheme.colorScheme.outline
        },
    )
}

@Composable
private fun TransportSegment(
    label: String,
    selected: Boolean,
    available: Boolean,
    availabilityDescription: String,
    onDarkBackdrop: Boolean,
    onClick: () -> Unit,
) {
    val contentColor = if (onDarkBackdrop) {
        if (selected) RoySignalCyan else Color.White.copy(alpha = 0.70f)
    } else if (selected) {
        MaterialTheme.colorScheme.primary
    } else {
        MaterialTheme.colorScheme.onSurfaceVariant
    }
    val dotColor = if (available) {
        if (onDarkBackdrop) RoySignalCyan else MaterialTheme.colorScheme.tertiary
    } else {
        if (onDarkBackdrop) Color.White.copy(alpha = 0.30f) else MaterialTheme.colorScheme.outlineVariant
    }
    Column(
        modifier = Modifier
            .heightIn(min = 42.dp)
            .selectable(selected = selected, role = Role.Tab, onClick = onClick)
            .padding(horizontal = 6.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.Center,
    ) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Box(
                modifier = Modifier
                    .size(6.dp)
                    .clip(CircleShape)
                    .background(dotColor)
                    .semantics { contentDescription = availabilityDescription },
            )
            Spacer(modifier = Modifier.width(5.dp))
            Text(
                text = label,
                style = MaterialTheme.typography.labelSmall.copy(
                    fontWeight = FontWeight.SemiBold,
                    letterSpacing = 0.35.sp,
                ),
                color = contentColor,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                modifier = Modifier.drawBehind {
                    if (selected) {
                        val y = size.height + 3.dp.toPx()
                        drawLine(
                            color = contentColor,
                            start = Offset(0f, y),
                            end = Offset(size.width, y),
                            strokeWidth = 2.dp.toPx(),
                        )
                    }
                },
            )
        }
    }
}
