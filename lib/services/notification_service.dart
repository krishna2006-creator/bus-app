import 'dart:async';
import 'dart:convert';
import 'package:firebase_core/firebase_core.dart';
import 'package:firebase_messaging/firebase_messaging.dart';
import 'package:flutter/material.dart';
import 'package:flutter/foundation.dart';
import 'package:shared_preferences/shared_preferences.dart';
import 'package:agni_college_bus_tracker/models/app_notification.dart';
import 'package:agni_college_bus_tracker/models/bus_location.dart';
import 'package:agni_college_bus_tracker/models/user.dart';
import 'package:agni_college_bus_tracker/services/api_service.dart';
import 'package:web_socket_channel/web_socket_channel.dart';
import 'package:permission_handler/permission_handler.dart';
import 'package:flutter_local_notifications/flutter_local_notifications.dart';

@pragma('vm:entry-point')
Future<void> _firebaseMessagingBackgroundHandler(RemoteMessage message) async {
  try {
    await Firebase.initializeApp();
  } catch (_) {}
  debugPrint('Handling background notification: ${message.messageId}');
}

class NotificationService extends ChangeNotifier {
  static const _legacyNotificationsKey = 'notifications';
  String get _userStorageKey => _currentUserId ?? 'guest';
  String get _notificationsKey => 'notifications_$_userStorageKey';
  String get _badgeCountKey => 'badge_count_$_userStorageKey';

  List<AppNotification> _notifications = [];
  int _badgeCount = 0;
  String? _currentUserId;
  WebSocketChannel? _channel;
  StreamSubscription<String>? _tokenRefreshSubscription;
  final StreamController<Map<String, dynamic>> _messageController =
      StreamController<Map<String, dynamic>>.broadcast();

  Stream<Map<String, dynamic>> get messages => _messageController.stream;

  List<AppNotification> get notifications => _notifications;
  int get badgeCount => _badgeCount;

  Future<void> initialize(String? userId, String? authToken) async {
    _currentUserId = userId;
    _notifications = [];
    _badgeCount = 0;
    try {
      await _initLocalNotifications();
    } catch (e) {
      debugPrint('Failed to initialize local notifications: $e');
    }

    try {
      await requestPermissions();
    } catch (e) {
      debugPrint('Failed to request notification permissions: $e');
    }

    await _loadSavedNotifications();

    try {
      await _initializeFirebaseMessaging();
    } catch (e) {
      debugPrint('Failed to initialize FCM: $e');
    }

    if (userId != null && authToken != null) {
      _connectNotificationWebSocket(userId, authToken);
    }
    notifyListeners();
  }

  Future<void> _initializeFirebaseMessaging() async {
    try {
      const androidChannel = AndroidNotificationChannel(
        'bus_tracking_channel',
        'Bus Tracking Notifications',
        description: 'Notifications for bus tracking updates and alerts',
        importance: Importance.high,
        sound: null,
      );

      final androidImplementation = FlutterLocalNotificationsPlugin()
          .resolvePlatformSpecificImplementation<
              AndroidFlutterLocalNotificationsPlugin>();
      if (androidImplementation != null) {
        await androidImplementation.createNotificationChannel(androidChannel);
      }

      await FirebaseMessaging.instance
          .setForegroundNotificationPresentationOptions(
        // Foreground messages are rendered by _handleForegroundMessage.
        // Enabling the OS alert here would display every FCM message twice.
        alert: false,
        badge: true,
        sound: true,
      );

      // Handle foreground messages
      FirebaseMessaging.onMessage.listen(_handleForegroundMessage);

      // Handle background/terminated messages
      FirebaseMessaging.onBackgroundMessage(
          _firebaseMessagingBackgroundHandler);

      // Handle notification tap when app is in background/terminated
      FirebaseMessaging.onMessageOpenedApp.listen(_handleNotificationTap);

      // Check if app was opened from a terminated state via notification
      final initialMessage =
          await FirebaseMessaging.instance.getInitialMessage();
      if (initialMessage != null) {
        _handleNotificationTap(initialMessage);
      }

      final fcmToken = await FirebaseMessaging.instance.getToken();
      if (fcmToken != null) {
        await _sendTokenToBackend(fcmToken);
      }
      _tokenRefreshSubscription ??=
          FirebaseMessaging.instance.onTokenRefresh.listen((token) {
        _sendTokenToBackend(token);
      });
    } catch (e) {
      debugPrint('Error initializing Firebase Messaging: $e');
    }
  }

  void _handleNotificationTap(RemoteMessage message) async {
    final data = message.data;
    final notificationType = data['notificationType'] ?? data['category'];
    final targetScreen = data['targetScreen'];
    final entityId = data['entityId'];
    final title = message.notification?.title ?? data['title'];
    final body = message.notification?.body ?? data['body'];

    if (title != null && body != null) {
      await addNotification(
        AppNotification(
          id: data['eventId']?.toString() ??
              message.messageId ??
              DateTime.now().millisecondsSinceEpoch.toString(),
          userId: _currentUserId ?? '',
          title: title,
          message: body,
          category: notificationType,
          notificationType: notificationType,
          targetScreen: targetScreen,
          entityId: entityId,
          payload: Map<String, dynamic>.from(data),
        ),
        showLocalNotification: false,
      );
    }

    debugPrint(
        'Notification tapped: type=$notificationType, screen=$targetScreen, entityId=$entityId');

    await _queueNavigation({
      'messageId': message.messageId,
      'notificationType': notificationType,
      'targetScreen': targetScreen,
      'entityId': entityId,
      'payload': data,
      ...data,
    });
  }

  Future<void> _sendTokenToBackend(String token) async {
    try {
      await ApiService.registerDeviceToken(token);
    } catch (e) {
      debugPrint('Failed to register FCM token: $e');
    }
  }

  void _handleForegroundMessage(RemoteMessage message) async {
    final data = message.data;
    final notificationType =
        data['notificationType'] ?? data['category'] ?? 'general';
    final targetScreen = data['targetScreen'];
    final entityId = data['entityId'];

    final notification = AppNotification(
      id: data['eventId']?.toString() ??
          message.messageId ??
          DateTime.now().millisecondsSinceEpoch.toString(),
      userId: _currentUserId ?? '',
      title: message.notification?.title ?? 'Notification',
      message: message.notification?.body ?? '',
      category: notificationType,
      notificationType: notificationType,
      targetScreen: targetScreen,
      entityId: entityId,
      payload: data.isNotEmpty ? Map<String, dynamic>.from(data) : null,
      createdAt: DateTime.now(),
      soundEnabled: true,
    );
    await addNotification(notification);
  }

  final FlutterLocalNotificationsPlugin _localNotifications =
      FlutterLocalNotificationsPlugin();

  bool _localNotificationsInitialized = false;
  Future<void> Function(Map<String, dynamic>)? _navigationHandler;
  String? _lastHandledNavigationId;

  void setNavigationHandler(
      Future<void> Function(Map<String, dynamic>) handler) {
    _navigationHandler = handler;
  }

  /// Resolves notification destinations to routes that are safe to open
  /// without route arguments (in particular, /track-bus-maps needs a Bus).
  static String resolveTargetPath(Map<String, dynamic> data, UserRole? role) {
    final type = (data['notificationType'] ?? data['category'] ?? '')
        .toString()
        .toLowerCase();
    final requested = data['targetScreen']?.toString();
    final rolePrefix = switch (role) {
      UserRole.admin => '/admin',
      UserRole.staff => '/staff',
      UserRole.driver => '/driver',
      _ => '/student',
    };
    final dashboard = '$rolePrefix/dashboard';

    if (type.contains('announcement') ||
        (requested?.contains('announcements') ?? false)) {
      return '$rolePrefix/announcements';
    }
    if (type.contains('document') ||
        (requested?.contains('documents') ?? false)) {
      return '$rolePrefix/documents';
    }
    if (type.contains('feedback')) {
      return role == UserRole.admin ? '/admin/feedback' : dashboard;
    }
    if (type.contains('request')) {
      return role == UserRole.admin
          ? '/admin/requests'
          : '$rolePrefix/my-requests';
    }
    if (type.contains('stop_prediction') || type.contains('stop-prediction')) {
      return role == UserRole.student ? '/student/stop-prediction' : dashboard;
    }
    if (type.contains('boarding_confirmation')) {
      return role == UserRole.student ? '/student/stop-prediction' : dashboard;
    }
    if (type.contains('location') ||
        type.contains('bus_arriv') ||
        type.contains('bus_approach') ||
        type.contains('bus_depart')) {
      return switch (role) {
        UserRole.admin => '/admin/live-tracking',
        UserRole.staff => '/staff/live-tracking',
        UserRole.student => '/student/live-tracking',
        _ => dashboard,
      };
    }

    const safeRoutes = {
      '/notifications',
      '/student/live-tracking',
      '/staff/live-tracking',
      '/admin/live-tracking',
      '/student/stop-prediction',
    };
    if (requested != null && safeRoutes.contains(requested)) return requested;
    return dashboard;
  }

  Future<void> _initLocalNotifications() async {
    if (kIsWeb) return;
    if (_localNotificationsInitialized) return;

    const androidInit = AndroidInitializationSettings('');
    const iosInit = DarwinInitializationSettings(
      requestAlertPermission: true,
      requestBadgePermission: true,
      requestSoundPermission: true,
    );

    const initSettings = InitializationSettings(
      android: androidInit,
      iOS: iosInit,
    );

    await _localNotifications.initialize(
      settings: initSettings,
      onDidReceiveNotificationResponse: (details) {
        // Handle local notification tap
        final payload = details.payload;
        if (payload != null) {
          try {
            final data = json.decode(payload);
            _queueNavigation(data);
          } catch (e) {
            debugPrint('Error parsing notification payload: $e');
          }
        }
      },
    );

    _localNotificationsInitialized = true;
  }

  Future<void> _queueNavigation(Map<String, dynamic> data) async {
    final navigationId =
        (data['messageId'] ?? data['eventId'] ?? data['id'])?.toString();
    if (navigationId != null && navigationId == _lastHandledNavigationId) {
      return;
    }
    _lastHandledNavigationId = navigationId;
    final prefs = await SharedPreferences.getInstance();
    await prefs.setString('pending_notification_navigation', json.encode(data));
    if (_navigationHandler != null) {
      await _navigationHandler!(data);
      await prefs.remove('pending_notification_navigation');
    }
  }

  Future<void> processPendingNavigation() async {
    final prefs = await SharedPreferences.getInstance();
    final navData = prefs.getString('pending_notification_navigation');
    if (navData != null) {
      try {
        final data = Map<String, dynamic>.from(json.decode(navData) as Map);
        if (_navigationHandler != null) {
          await _navigationHandler!(data);
          await prefs.remove('pending_notification_navigation');
        }
      } catch (e) {
        debugPrint('Invalid pending notification navigation: $e');
        await prefs.remove('pending_notification_navigation');
      }
    }
  }

  Future<void> requestPermissions() async {
    if (kIsWeb) return;

    var status = await Permission.notification.status;
    if (status.isDenied) {
      await Permission.notification.request();
    }

    var locStatus = await Permission.locationWhenInUse.status;
    if (locStatus.isDenied) {
      await Permission.locationWhenInUse.request();
    }

    await _initLocalNotifications();
  }

  Future<void> _connectNotificationWebSocket(
      String userId, String? authToken) async {
    try {
      final token = authToken ?? await ApiService.getToken();
      if (token == null) {
        debugPrint("No auth token available for WebSocket");
        return;
      }

      final baseUrl = ApiService.baseUrl.replaceFirst('http', 'ws');
      final uri = Uri.parse('$baseUrl/ws?token=$token');

      _channel = WebSocketChannel.connect(uri);
      _channel!.stream.listen((message) async {
        try {
          final data = json.decode(message);
          if (data['type'] == 'NOTIFICATION' &&
              data['user_id']?.toString() != userId) {
            debugPrint('Ignoring notification addressed to another user');
            return;
          }
          _messageController.add(data);

          if (data['type'] == 'NOTIFICATION') {
            final payload = data['payload'] ?? {};
            final n = AppNotification(
              id: payload['id'] ??
                  DateTime.now().millisecondsSinceEpoch.toString(),
              userId: userId,
              title: payload['title'] ?? 'Notification',
              message: payload['message'] ?? '',
              category: payload['category'] ?? 'default',
              notificationType: payload['notificationType'],
              targetScreen: payload['targetScreen'],
              entityId: payload['entityId'],
              payload: {
                ...Map<String, dynamic>.from(payload['data'] ?? const {}),
                if (payload['eventId'] != null)
                  'eventId': payload['eventId'].toString(),
              },
              createdAt: DateTime.now(),
              soundEnabled: true,
            );

            await addNotification(
              n,
              showLocalNotification: WidgetsBinding.instance.lifecycleState ==
                  AppLifecycleState.resumed,
            );
          }
        } catch (e) {
          debugPrint("Notification WS Error: $e");
        }
      }, onError: (error) {
        debugPrint("Notification WebSocket error: $error");
        _scheduleNotificationReconnect(userId, token);
      }, onDone: () {
        _scheduleNotificationReconnect(userId, token);
      });
    } catch (e) {
      debugPrint("Failed to connect notification WebSocket: $e");
    }
  }

  void _scheduleNotificationReconnect(String userId, String token) {
    Future.delayed(const Duration(seconds: 5),
        () => _connectNotificationWebSocket(userId, token));
  }

  Future<void> reconnectAfterLogin(String userId) async {
    try {
      final previousUserId = _currentUserId;
      _currentUserId = userId;
      if (previousUserId != userId) {
        await _loadSavedNotifications();
      }
      _channel?.sink.close();
      await Future.delayed(const Duration(milliseconds: 500));
      final token = await ApiService.getToken();
      if (token != null) {
        await _connectNotificationWebSocket(userId, token);
      }
    } catch (e) {
      debugPrint("Error reconnecting notification service: $e");
    }
  }

  Future<void> _loadSavedNotifications() async {
    _notifications = [];
    _badgeCount = 0;
    final userId = _currentUserId;
    if (userId == null) {
      await _updateAppBadge();
      return;
    }

    final prefs = await SharedPreferences.getInstance();
    final jsonStr = prefs.getString(_notificationsKey) ??
        prefs.getString(_legacyNotificationsKey);
    if (jsonStr != null) {
      try {
        final List decoded = json.decode(jsonStr);
        _notifications = decoded
            .map((e) => AppNotification.fromJson(e as Map<String, dynamic>))
            .where((notification) => notification.userId == userId)
            .toList();
        await _save();
      } catch (e) {
        debugPrint('Failed to load notifications: $e');
      }
    }

    _badgeCount =
        _notifications.where((notification) => !notification.read).length;
    await _updateAppBadge();
    notifyListeners();
  }

  Future<void> addNotification(
    AppNotification n, {
    bool showLocalNotification = true,
  }) async {
    if (_currentUserId == null || n.userId != _currentUserId) {
      debugPrint('Ignoring notification addressed to another user');
      return;
    }

    final now = DateTime.now();
    final eventId = n.payload?['eventId']?.toString();
    if (_notifications.any((item) => item.id == n.id)) {
      return;
    }
    if (eventId != null &&
        _notifications
            .any((item) => item.payload?['eventId']?.toString() == eventId)) {
      debugPrint('Duplicate event notification suppressed');
      return;
    }
    final existing = _notifications.firstWhere(
      (x) =>
          x.userId == n.userId &&
          x.title == n.title &&
          x.message == n.message &&
          now.difference(x.createdAt).inSeconds < 2,
      orElse: () => n,
    );

    if (existing.id != n.id) {
      debugPrint('Duplicate notification suppressed');
      return;
    }

    _notifications.insert(0, n);
    await _save();
    // Increment badge count when a new notification arrives
    _badgeCount++;
    await _updateAppBadge();
    notifyListeners();

    if (!kIsWeb && showLocalNotification) {
      try {
        final notifId =
            int.tryParse(n.id.toString()) ?? (n.id.hashCode & 0x7fffffff);

        await _localNotifications.show(
          id: notifId,
          title: n.title,
          body: n.message,
          notificationDetails: NotificationDetails(
            android: AndroidNotificationDetails(
              'bus_tracking_channel',
              'Bus Tracking Notifications',
              channelDescription:
                  'Notifications for bus tracking updates and alerts',
              importance: Importance.high,
              priority: Priority.high,
              playSound: true,
              enableVibration: true,
              visibility: NotificationVisibility.public,
              icon: '@mipmap/ic_launcher',
              color: const Color(0xFF1976D2),
              channelShowBadge: true,
              enableLights: true,
              ledColor: const Color(0xFF1976D2),
              ledOnMs: 1000,
              ledOffMs: 500,
            ),
            iOS: const DarwinNotificationDetails(
              presentAlert: true,
              presentSound: true,
              presentBadge: true,
              sound: 'default.wav',
            ),
          ),
          payload: json.encode({
            'category': n.category,
            'id': n.id,
            'notificationType': n.notificationType,
            'targetScreen': n.targetScreen,
            'entityId': n.entityId,
          }),
        );
      } catch (e) {
        debugPrint("Error showing local notification: $e");
      }
    }
  }

  Future<void> broadcastNotification(
      String title, String message, List<User> allUsers) async {
    try {
      await ApiService.createAnnouncement(title, message, 'all');
    } catch (e) {
      debugPrint('Error sending backend broadcast notification: $e');
    }
  }

  Future<void> markRead(String id) async {
    final idx = _notifications.indexWhere((e) => e.id == id);
    if (idx == -1) return;
    _notifications[idx].read = true;
    await _save();
    // Decrement badge when a notification is read
    if (_badgeCount > 0) {
      _badgeCount--;
      await _updateAppBadge();
    }
    notifyListeners();
  }

  Future<void> deleteNotification(String id) async {
    _notifications.removeWhere((n) => n.id == id);
    await _save();
    // Decrement badge when a notification is deleted
    if (_badgeCount > 0) {
      _badgeCount--;
      await _updateAppBadge();
    }
    notifyListeners();
  }

  /// Clear all badge count (when user opens app or views all notifications)
  Future<void> clearBadge() async {
    _badgeCount = 0;
    await _updateAppBadge();
    notifyListeners();
  }

  /// Update the app icon badge on the home screen
  Future<void> _updateAppBadge() async {
    final prefs = await SharedPreferences.getInstance();
    await prefs.setInt(_badgeCountKey, _badgeCount);
  }

  List<AppNotification> forUser(String userId) {
    return _notifications.where((n) {
      if (n.userId == userId) return true;
      return false;
    }).toList();
  }

  Future<void> notifyPinnedUsers(BusLocation loc, List<User> allUsers) async {
    final bus = loc.busNumber;
    final ts = DateTime.now();
    for (final u in allUsers) {
      if ((u.role == UserRole.student || u.role == UserRole.staff) &&
          (u.pinnedBuses.contains(bus))) {
        final n = AppNotification(
          id: '${u.id}_${ts.millisecondsSinceEpoch}_$bus',
          userId: u.id,
          title: 'Bus $bus started sharing location',
          message: 'Driver has started sharing live location for bus $bus',
          busNumber: bus,
          category: 'LOCATION_STARTED',
          notificationType: 'location_started',
          targetScreen: '/track-bus-maps',
          createdAt: ts,
          soundEnabled: true,
        );
        await addNotification(n);
      }
    }
  }

  Future<void> notifyBusArriving(
      String userId, String busNumber, String pickupPoint) async {
    final notification = AppNotification(
      id: 'bus_arriving_${userId}_${DateTime.now().millisecondsSinceEpoch}',
      userId: userId,
      title: '🚌 Bus Arriving!',
      message: 'Bus $busNumber is arriving at $pickupPoint',
      busNumber: busNumber,
      category: 'BUS_ARRIVING',
      notificationType: 'bus_arriving',
      targetScreen: '/track-bus-maps',
      createdAt: DateTime.now(),
      soundEnabled: true,
    );
    await addNotification(notification);
  }

  Future<void> notifyBusArrivedAtCollege(
      String userId, String busNumber) async {
    final notification = AppNotification(
      id: 'bus_arrived_${userId}_${DateTime.now().millisecondsSinceEpoch}',
      userId: userId,
      title: '✅ Arrived!',
      message: 'Bus $busNumber has arrived at college',
      busNumber: busNumber,
      category: 'BUS_ARRIVED',
      notificationType: 'bus_arrived',
      targetScreen: '/track-bus-maps',
      createdAt: DateTime.now(),
      soundEnabled: true,
    );
    await addNotification(notification);
  }

  Future<void> notifyBusLeftBoarding(String userId, String busNumber) async {
    final notification = AppNotification(
      id: 'bus_left_boarding_${userId}_${DateTime.now().millisecondsSinceEpoch}',
      userId: userId,
      title: '🚗 Bus Departed',
      message: 'Bus $busNumber has left boarding point, heading to college',
      busNumber: busNumber,
      category: 'BUS_DEPARTED',
      notificationType: 'bus_departed',
      targetScreen: '/track-bus-maps',
      createdAt: DateTime.now(),
      soundEnabled: true,
    );
    await addNotification(notification);
  }

  Future<void> notifyDistanceUpdate(String userId, String busNumber,
      double distanceKm, int minutesETA) async {
    // CRITICAL FIX: Do NOT send notifications for distance updates
    // Distance updates should only be shown in the tracking UI, not as notifications
    // Notifications should only be sent for significant events (arriving, arrived, departed)
    debugPrint(
        'Distance update suppressed (no notification sent): $busNumber is ${distanceKm.toStringAsFixed(1)} km away');
  }

  Future<void> _save() async {
    final prefs = await SharedPreferences.getInstance();
    final jsonStr = json.encode(_notifications.map((e) => e.toJson()).toList());
    await prefs.setString(_notificationsKey, jsonStr);
  }

  @override
  void dispose() {
    _tokenRefreshSubscription?.cancel();
    _messageController.close();
    _channel?.sink.close();
    super.dispose();
  }
}
