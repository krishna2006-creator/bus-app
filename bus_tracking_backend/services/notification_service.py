"""
Notification Service - Handles all real-time notifications
Supports WebSocket + FCM push notifications for:
- Pinned bus live tracking started
- Pinned bus location updates
- Pinned bus approaching stop (2km, 1km, 500m geofences)
- Pinned bus reached stop
- Pinned bus completed trip
- Driver live location started
- Student shared location update
Fixed: All FCM notifications now include sound for delivery to admin, staff, and students
Fixed: Pinned bus notifications trigger correctly when bus is pinned and any student/driver shares location
Fixed: Admin announcements (messages, documents, feedback requests) send to all users with sound
Fixed: Students receive messages same as admin/staff
Fixed: Notifications now broadcast CONCURRENTLY to all users for instant delivery (no sequential delay)
"""
from sqlalchemy.orm import Session
from ..database import models
from .websocket_manager_v2 import manager
from .firebase_service import firebase_service
from datetime import datetime
import logging
import requests
import asyncio
from typing import Optional, List

from ..config import settings
from ..utils.auth_utils import normalize_role

logger = logging.getLogger(__name__)


class NotificationService:
    async def send_personal_notification(self, user_id, title: str, message: str, category: str, data: dict = None, priority: str = "high", sound: str = "default"):
        """Sends a real-time notification to a specific user session.
        Fixed: FCM notifications now include sound for delivery to admin, staff, and students.
        Fixed: FCM sends are now non-blocking (fire-and-forget) for instant delivery.
        Fixed: notificationType and targetScreen are extracted from data and placed at top level of payload for Flutter app."""
        u_id_str = str(user_id)

        # Extract notificationType and targetScreen from data for Flutter compatibility
        data_dict = data or {}
        category_name = str(category or "").lower()
        notification_type = data_dict.get("notificationType")
        if not notification_type:
            if "announcement" in category_name:
                notification_type = "announcement"
            elif "document" in category_name:
                notification_type = "document"
            elif "feedback" in category_name:
                notification_type = "feedback"
            elif "request" in category_name:
                notification_type = "request"
            elif "location" in category_name or "bus_" in category_name:
                notification_type = "location_updated"
        target_screen = data_dict.get("targetScreen")
        if not target_screen:
            target_screen = {
                "announcement": "/student/announcements",
                "document": "/student/documents",
                "feedback": "/student/feedback",
                "request": "/student/my-requests",
            }.get(notification_type)
        entity_id = data_dict.get("entityId")
        if entity_id is None:
            entity_id = (data_dict.get("announcement_id")
                         or data_dict.get("document_id")
                         or data_dict.get("request_id")
                         or data_dict.get("feedback_id"))

        event_id = str(data_dict.get("eventId") or f"{category}:{u_id_str}:{datetime.now().strftime('%Y%m%d%H%M%S%f')}")
        data_dict = {
            **data_dict,
            "eventId": event_id,
            "notificationType": notification_type,
            "targetScreen": target_screen,
            "entityId": str(entity_id) if entity_id is not None else None,
        }
        data_dict = {key: value for key, value in data_dict.items()
                     if value is not None}
        notification = {
            "type": "NOTIFICATION",
            "payload": {
                "id": datetime.now().strftime("%Y%m%d%H%M%S%f"),
                "title": title,
                "message": message,
                "category": category,
                "priority": priority,
                "sound": sound,
                "notificationType": notification_type,
                "targetScreen": target_screen,
                "entityId": entity_id,
                "eventId": event_id,
                "data": data_dict
            }
        }

        # Send WebSocket message immediately (non-blocking)
        sent_count = await manager.send_personal_message(u_id_str, notification)

        # Fire-and-forget FCM push - don't block the notification delivery
        try:
            from ..database.database import SessionLocal
            db = SessionLocal()
            try:
                tokens = db.query(models.DeviceToken).filter(models.DeviceToken.user_id == u_id_str).all()
                if tokens:
                    token_list = [t.token for t in tokens]
                    # Run FCM in background task - don't block notification delivery
                    asyncio.create_task(
                        asyncio.to_thread(
                            self._send_fcm_notifications,
                            token_list, title, message, data_dict, sound
                        )
                    )
            finally:
                db.close()
        except Exception as exc:
            logger.warning(f"FCM dispatch failed for {u_id_str}: {exc}")

        if sent_count == 0:
            logger.debug(f"User {u_id_str} is offline. Notification '{category}' not delivered via WebSocket.")
        return sent_count > 0

    def _send_fcm_notifications(self, tokens: list, title: str, message: str, data: dict, sound: str = "default"):
        """Send FCM notifications using Firebase Admin SDK.
        Fixed: includes sound parameter for delivery to admin, staff, and students with sound."""
        if not tokens:
            return
        try:
            firebase_service.send_multicast(tokens, title, message, data, sound=sound)
        except Exception as exc:
            logger.warning(f"FCM send failed: {exc}")
            if settings.FCM_SERVER_KEY:
                headers = {
                    "Authorization": f"key={settings.FCM_SERVER_KEY}",
                    "Content-Type": "application/json",
                }
                payload = {
                    "to": tokens[0] if len(tokens) == 1 else None,
                    "registration_ids": tokens if len(tokens) > 1 else None,
                    "priority": "high",
                    "notification": {"title": title, "body": message, "sound": sound},
                    "data": data,
                }
                try:
                    requests.post(settings.FCM_API_URL, headers=headers, json=payload, timeout=10)
                except Exception as exc2:
                    logger.warning(f"FCM REST fallback failed: {exc2}")

    async def broadcast_to_role(self, db: Session, title: str, message: str, category: str, target_role: str = "all", data: dict = None, exclude_user_id: int = None, sound: str = "default"):
        """Broadcasts a notification to ALL users of a specific role (WebSocket + FCM).
        Sends to ALL users in the database with that role, not just WebSocket-connected ones.
        This ensures offline users still get FCM push notifications.
        If exclude_user_id is provided, that user will not receive the notification.
        Fixed: includes sound for delivery to admin, staff, and students with sound.
        Fixed: Students receive messages same as admin/staff.
        Fixed: Uses asyncio.gather to send to ALL users CONCURRENTLY - no more sequential delays."""
        role_norm = target_role.lower() if target_role else "all"
        query = db.query(models.User)
        if role_norm != 'all':
            normalized_role = normalize_role(role_norm)
            query = query.filter(models.User.role == normalized_role)
        
        all_users = query.all()
        
        # Filter out excluded user
        users_to_notify = [
            user for user in all_users
            if exclude_user_id is None or user.id != exclude_user_id
        ]
        
        # Send notifications CONCURRENTLY to all users for instant delivery
        if users_to_notify:
            await asyncio.gather(*[
                self.send_personal_notification(user.id, title, message, category, data=data, sound=sound)
                for user in users_to_notify
            ], return_exceptions=True)
        
        logger.info(f"Broadcast '{category}' sent to {len(users_to_notify)} {target_role} users CONCURRENTLY (WebSocket + FCM) with sound.")

    async def notify_pinned_users(self, db: Session, bus_id: int, title: str, message: str, category: str = "pinned_bus", data: dict = None, sound: str = "default", exclude_user_id: int = None):
        """
        Notify ALL users who have pinned a specific bus.
        Works for both online and offline users (sends FCM to all).
        Fixed: includes sound for delivery to admin, staff, and students with sound.
        Fixed: triggers correctly when bus is pinned and any student/driver shares location.
        Fixed: Uses asyncio.gather to send to ALL pinned users CONCURRENTLY."""
        user_id_str = str(bus_id)
        pinned_records = db.query(models.PinnedBus).filter(
            models.PinnedBus.bus_id == bus_id
        ).all()

        # Filter out excluded user
        records_to_notify = [
            record for record in pinned_records
            if exclude_user_id is None or str(record.user_id) != str(exclude_user_id)
        ]

        # Send to all pinned users CONCURRENTLY
        if records_to_notify:
            await asyncio.gather(*[
                self.send_personal_notification(
                    record.user_id,
                    title,
                    message,
                    category,
                    data=data,
                    sound=sound
                )
                for record in records_to_notify
            ], return_exceptions=True)

        # send_personal_notification already delivers both WebSocket and token-based
        # FCM notifications. Do not also publish to the bus topic: topic subscribers
        # include excluded users and receive a second copy of every event.
        logger.info(f"Pinned bus notification '{category}' sent to {len(records_to_notify)} users for bus {bus_id} with sound")
        return len(records_to_notify)

    async def notify_pinned_bus_tracking_started(self, db: Session, bus_id: int, bus_number: str, driver_name: str = "Driver"):
        """Notify when a driver starts live tracking for a pinned bus.
        Fixed: triggers correctly when bus is pinned and driver shares location."""
        await self.notify_pinned_users(
            db, bus_id,
            title="Live Tracking Started",
            message=f"Your pinned bus {bus_number} has started live location sharing.",
            category="PINNED_BUS_LIVE_STARTED",
            data={
                "bus_id": bus_id,
                "bus_number": bus_number,
                "notificationType": "location_started",
                "targetScreen": "/track-bus-maps"
            }
        )

    async def notify_pinned_bus_location_updated(self, db: Session, bus_id: int, bus_number: str):
        """Notify pinned users when bus location is updated."""
        # CRITICAL FIX: Do NOT send notifications for regular location updates
        # Only notify for significant events (started, approaching, arrived, stopped)
        logger.debug(f"Location update for bus {bus_number} suppressed (no notification)")

    async def notify_pinned_bus_approaching_stop(self, db: Session, bus_id: int, bus_number: str, stop_name: str, distance_km: float):
        """Notify pinned users when bus is approaching their selected stop."""
        if distance_km <= 0.5:
            message = f"Your pinned bus {bus_number} is arriving soon at {stop_name}."
        elif distance_km <= 1.0:
            message = f"Your pinned bus {bus_number} is 1 km away from {stop_name}."
        elif distance_km <= 2.0:
            message = f"Your pinned bus {bus_number} is 2 km away from {stop_name}."
        else:
            return  # Don't notify beyond 2km

        data = {
            "bus_id": bus_id,
            "bus_number": bus_number,
            "stop_name": stop_name,
            "distance_km": distance_km,
            "notificationType": "bus_arriving" if distance_km <= 0.5 else "bus_approaching",
            "targetScreen": "/track-bus-maps"
        }

        if distance_km <= 0.5:
            await self.notify_pinned_users(
                db, bus_id,
                title=f"Bus {bus_number} Arriving Soon!",
                message=message,
                category="PINNED_BUS_ARRIVING",
                data=data
            )
        else:
            await self.notify_pinned_users(
                db, bus_id,
                title=f"Bus {bus_number} Approaching",
                message=message,
                category="PINNED_BUS_APPROACHING",
                data=data
            )

    async def notify_pinned_bus_reached_stop(self, db: Session, bus_id: int, bus_number: str, stop_name: str):
        """Notify pinned users when bus has reached their stop."""
        await self.notify_pinned_users(
            db, bus_id,
            title=f"Bus {bus_number} Has Reached!",
            message=f"Your pinned bus {bus_number} has reached {stop_name}.",
            category="PINNED_BUS_REACHED",
            data={
                "bus_id": bus_id,
                "bus_number": bus_number,
                "stop_name": stop_name,
                "notificationType": "bus_arrived",
                "targetScreen": "/track-bus-maps"
            }
        )

    async def notify_pinned_bus_trip_completed(self, db: Session, bus_id: int, bus_number: str):
        """Notify pinned users when bus completes its trip (stops sharing)."""
        await self.notify_pinned_users(
            db, bus_id,
            title=f"Bus {bus_number} Trip Completed",
            message=f"Your pinned bus {bus_number} has completed its trip.",
            category="PINNED_BUS_TRIP_COMPLETED",
            data={
                "bus_id": bus_id,
                "bus_number": bus_number,
                "notificationType": "location_stopped",
                "targetScreen": "/track-bus-maps"
            }
        )

    async def notify_student_shared_location(self, db: Session, bus_id: int, bus_number: str, student_id: str = None):
        """Notify pinned users when a student shares location for their pinned bus.
        Fixed: Does NOT send notification to the student who is sharing (the sharer).
        Fixed: includes sound for delivery to admin, staff, and students with sound."""
        await self.notify_pinned_users(
            db, bus_id,
            title="Live Location Updated",
            message=f"Your pinned bus {bus_number} location has been updated by a community contributor.",
            category="COMMUNITY_LOCATION_UPDATE",
            data={
                "bus_id": bus_id,
                "bus_number": bus_number,
                "shared_by": "student",
                "notificationType": "location_updated",
                "targetScreen": "/track-bus-maps"
            },
            exclude_user_id=student_id
        )

    async def notify_admin_announcement(self, db: Session, title: str, message: str, category: str = "announcement", data: dict = None, exclude_user_id: int = None):
        """Admin announcement: send notification to ALL users (admin, staff, students, drivers) with sound.
        Fixed: Admin announcements (messages, documents, feedback requests) send to all users with sound.
        Fixed: Students receive messages same as admin/staff."""
        await self.broadcast_to_role(
            db,
            title=title,
            message=message,
            category=category,
            target_role="all",
            data=data,
            exclude_user_id=exclude_user_id,
            sound="default"
        )


notification_service = NotificationService()