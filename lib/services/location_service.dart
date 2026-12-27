import 'dart:async';
import 'dart:convert';
import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:geolocator/geolocator.dart';
import 'package:shared_preferences/shared_preferences.dart';
import 'package:http/http.dart' as http;
import 'package:agni_college_bus_tracker/models/bus_location.dart';
import 'package:agni_college_bus_tracker/models/user.dart';
import 'package:agni_college_bus_tracker/services/api_service.dart';

class LocationService extends ChangeNotifier {
  static const _androidSharingChannel = MethodChannel('agni/location_sharing');
  static const _driverLocationsKey = 'driver_locations';
  static const _studentLocationsKey = 'student_locations';
  static const _sharingBusIdKey = 'student_location_sharing_bus_id';
  static const _sharingBusNumberKey = 'student_location_sharing_bus_number';

  Map<String, BusLocation> _driverLocations = {};
  Map<String, BusLocation> _studentLocations = {};
  Timer? _cleanupTimer;
  Timer? _syncTimer;
  Timer? _sharingRefreshTimer;
  StreamSubscription? _websocketSubscription;
  StreamSubscription<Position>? _sharingSubscription;
  int? _sharingBusId;
  String? _sharingBusNumber;
  String? _sharingError;
  bool _isFetchingLatestLocations = false;
  bool _initialAndroidUploadPending = false;

  Map<String, BusLocation> get driverLocations => _driverLocations;
  Map<String, BusLocation> get studentLocations => _studentLocations;
  bool get isStudentLocationSharing => _sharingSubscription != null;
  int? get sharingBusId => _sharingBusId;
  String? get sharingError => _sharingError;

  Map<String, BusLocation> get allLocations => {
        ..._studentLocations,
        ..._driverLocations,
      };

  void listenToWebSocketUpdates(Stream<Map<String, dynamic>> messageStream) {
    _websocketSubscription?.cancel();
    _websocketSubscription = messageStream.listen((data) {
      try {
        final type = (data['type'] as String? ?? '').toUpperCase();
        final payload = data['payload'] as Map<String, dynamic>? ?? data;

        // Handle STOP_SHARING - remove marker immediately
        if (type == 'STOP_SHARING') {
          final busId = payload['bus_number']?.toString() ??
              payload['bus_id']?.toString() ??
              '';
          if (busId.isNotEmpty) {
            removeLocation(busId);
            debugPrint('🗑️ Removed $busId via STOP_SHARING');
          }
          return;
        }

        if (type == 'LOCATION_CLEARED') {
          final busId = payload['bus_number']?.toString() ??
              payload['bus_id']?.toString() ??
              '';
          if (busId.isNotEmpty) {
            removeLocation(busId);
            debugPrint('🗑️ Cleared location for bus $busId');
          }
          return;
        }

        if (type == 'LOCATION_UPDATE') {
          final latitude = (payload['latitude'] as num?)?.toDouble() ?? 0.0;
          final longitude = (payload['longitude'] as num?)?.toDouble() ?? 0.0;
          final speed = (payload['speed'] as num?)?.toDouble() ?? 0.0;
          final role = (data['role'] as String?)?.toLowerCase() ??
              (payload['user_role'] as String?)?.toLowerCase() ??
              (payload['role'] as String?)?.toLowerCase() ??
              '';

          final effectiveBusId = payload['bus_number']?.toString() ??
              payload['bus_id']?.toString() ??
              payload['id']?.toString() ??
              '';

          if (effectiveBusId.isNotEmpty &&
              (latitude != 0.0 || longitude != 0.0)) {
            final location = BusLocation(
              busNumber: effectiveBusId,
              latitude: latitude,
              longitude: longitude,
              speed: speed,
              timestamp:
                  DateTime.tryParse(payload['timestamp']?.toString() ?? '') ??
                      DateTime.now(),
              userType: role == 'driver' || payload['entity_type'] == 'bus'
                  ? UserRole.driver
                  : UserRole.student,
              isSharedByStudent: payload['entity_type'] == 'student' ||
                  payload['is_public'] == true ||
                  data['is_public'] == true ||
                  role == 'student',
            );
            updateLocation(location);
          }
        }
      } catch (e) {
        debugPrint('Error processing WebSocket location update: $e');
      }
    });
  }

  Future<void> initialize() async {
    await _loadLocations();
    await fetchAllLatestLocations();
    await _restoreStudentLocationSharing();

    _syncTimer?.cancel();
    _syncTimer = Timer.periodic(const Duration(seconds: 5), (_) {
      unawaited(fetchAllLatestLocations());
    });

    _cleanupTimer = Timer.periodic(const Duration(minutes: 1), (_) {
      final now = DateTime.now();
      bool changed = false;
      _driverLocations.removeWhere((key, value) {
        if (now.difference(value.timestamp).inMinutes > 10) {
          changed = true;
          return true;
        }
        return false;
      });
      _studentLocations.removeWhere((key, value) {
        if (now.difference(value.timestamp).inMinutes > 5) {
          changed = true;
          return true;
        }
        return false;
      });
      if (changed) notifyListeners();
    });
  }

  Future<void> fetchAllLatestLocations() async {
    if (_isFetchingLatestLocations) return;
    _isFetchingLatestLocations = true;
    try {
      final response = await http.get(
        Uri.parse('${ApiService.baseUrl}/tracking/locations/active'),
        headers: await ApiService.getHeaders(),
      );
      if (response.statusCode == 200) {
        final List<dynamic> data = json.decode(response.body);
        _driverLocations = {};
        _studentLocations = {};
        for (var item in data) {
          try {
            final location = BusLocation(
              busNumber: item['bus_number']?.toString() ??
                  item['entity_id']?.toString() ??
                  '',
              latitude: (item['latitude'] as num?)?.toDouble() ?? 0.0,
              longitude: (item['longitude'] as num?)?.toDouble() ?? 0.0,
              speed: (item['speed'] as num?)?.toDouble() ?? 0.0,
              timestamp: DateTime.parse(item['timestamp'] as String? ??
                  DateTime.now().toIso8601String()),
              userType: item['entity_type'] == 'student'
                  ? UserRole.student
                  : UserRole.driver,
              isSharedByStudent: item['entity_type'] == 'student',
            );
            if (location.userType == UserRole.student) {
              _studentLocations[location.busNumber] = location;
            } else {
              _driverLocations[location.busNumber] = location;
            }
          } catch (e) {
            debugPrint('Error parsing location: $e');
          }
        }
        await _saveLocations();
        notifyListeners();
      }
    } catch (e) {
      debugPrint('Error fetching latest locations: $e');
    } finally {
      _isFetchingLatestLocations = false;
    }
  }

  Future<void> updateLocation(BusLocation newLocation) async {
    if (newLocation.userType == UserRole.driver) {
      _driverLocations[newLocation.busNumber] = newLocation;
    } else {
      _studentLocations[newLocation.busNumber] = newLocation;
    }
    await _saveLocations();
    notifyListeners();
  }

  Future<void> startStudentLocationSharing({
    required int busId,
    required String busNumber,
  }) async {
    if (_sharingSubscription != null) {
      if (_sharingBusId == busId) return;
      throw StateError(
        'Stop the current location share before choosing another bus.',
      );
    }

    final permission = await Geolocator.checkPermission();
    if (permission == LocationPermission.denied ||
        permission == LocationPermission.deniedForever) {
      throw StateError(
        'Location permission is required to share your location.',
      );
    }
    if (!await Geolocator.isLocationServiceEnabled()) {
      throw StateError('Turn on device location to start sharing.');
    }

    _sharingBusId = busId;
    _sharingBusNumber = busNumber;
    _sharingError = null;
    _initialAndroidUploadPending =
        defaultTargetPlatform == TargetPlatform.android && !kIsWeb;
    final prefs = await SharedPreferences.getInstance();
    await prefs.setInt(_sharingBusIdKey, busId);
    await prefs.setString(_sharingBusNumberKey, busNumber);
    if (defaultTargetPlatform == TargetPlatform.android && !kIsWeb) {
      final token = await ApiService.getToken();
      if (token == null) {
        _sharingBusId = null;
        _sharingBusNumber = null;
        _initialAndroidUploadPending = false;
        await prefs.remove(_sharingBusIdKey);
        await prefs.remove(_sharingBusNumberKey);
        throw StateError('Sign in again before sharing your location.');
      }
      try {
        await _androidSharingChannel.invokeMethod<void>('start', {
          'busId': busId,
          'apiBaseUrl': ApiService.baseUrl,
          'authToken': token,
        });
      } catch (error, stackTrace) {
        _sharingBusId = null;
        _sharingBusNumber = null;
        await prefs.remove(_sharingBusIdKey);
        await prefs.remove(_sharingBusNumberKey);
        try {
          await _androidSharingChannel.invokeMethod<void>('stop');
        } on PlatformException catch (stopError) {
          debugPrint(
              'Could not roll back Android location service start: ${stopError.message}');
        } on MissingPluginException catch (stopError) {
          debugPrint(
              'Could not reach Android location service: ${stopError.message}');
        }
        Error.throwWithStackTrace(error, stackTrace);
      }
    }

    final settings = kIsWeb
        ? const LocationSettings(
            accuracy: LocationAccuracy.high,
            distanceFilter: 5,
          )
        : switch (defaultTargetPlatform) {
            TargetPlatform.android => const LocationSettings(
                accuracy: LocationAccuracy.high,
                distanceFilter: 5,
              ),
            TargetPlatform.iOS => AppleSettings(
                accuracy: LocationAccuracy.high,
                distanceFilter: 5,
                activityType: ActivityType.fitness,
                allowBackgroundLocationUpdates: true,
                showBackgroundLocationIndicator: true,
              ),
            _ => const LocationSettings(
                accuracy: LocationAccuracy.high,
                distanceFilter: 5,
              ),
          };

    try {
      _sharingSubscription = Geolocator.getPositionStream(
        locationSettings: settings,
      ).listen(
        (position) => unawaited(_onSharedPosition(position, busId, busNumber)),
        onError: (Object error) {
          _sharingError = 'Location updates stopped: $error';
          debugPrint(_sharingError);
          notifyListeners();
        },
      );
    } catch (error, stackTrace) {
      _sharingBusId = null;
      _sharingBusNumber = null;
      await prefs.remove(_sharingBusIdKey);
      await prefs.remove(_sharingBusNumberKey);
      if (defaultTargetPlatform == TargetPlatform.android && !kIsWeb) {
        try {
          await _androidSharingChannel.invokeMethod<void>('stop');
        } on PlatformException catch (stopError) {
          debugPrint(
              'Could not roll back Android location service: ${stopError.message}');
        } on MissingPluginException catch (stopError) {
          debugPrint(
              'Could not reach Android location service: ${stopError.message}');
        }
      }
      Error.throwWithStackTrace(error, stackTrace);
    }
    _sharingRefreshTimer?.cancel();
    _sharingRefreshTimer = Timer.periodic(const Duration(seconds: 30), (_) {
      unawaited(_refreshStudentLocationSafely());
    });
    notifyListeners();
  }

  Future<void> _refreshStudentLocationSafely() async {
    try {
      await refreshStudentLocation();
    } catch (error) {
      _sharingError = 'Location refresh failed: $error';
      debugPrint(_sharingError);
      notifyListeners();
    }
  }

  Future<bool> stopStudentLocationSharing() async {
    final busId = _sharingBusId;
    final busNumber = _sharingBusNumber;
    _sharingRefreshTimer?.cancel();
    _sharingRefreshTimer = null;
    await _sharingSubscription?.cancel();
    _sharingSubscription = null;
    if (defaultTargetPlatform == TargetPlatform.android && !kIsWeb) {
      try {
        await _androidSharingChannel.invokeMethod<void>('stop');
      } on PlatformException catch (error) {
        debugPrint('Could not stop Android location service: ${error.message}');
      }
    }
    _sharingBusId = null;
    _sharingBusNumber = null;

    final prefs = await SharedPreferences.getInstance();
    await prefs.remove(_sharingBusIdKey);
    await prefs.remove(_sharingBusNumberKey);

    if (busNumber != null && _studentLocations.remove(busNumber) != null) {
      await _saveLocations();
    }
    final cleared =
        busId == null || await ApiService.clearPublicLocation(busId);
    _sharingError = cleared
        ? null
        : 'Sharing stopped, but the server could not be notified.';
    notifyListeners();
    return cleared;
  }

  Future<void> refreshStudentLocation() async {
    final busId = _sharingBusId;
    final busNumber = _sharingBusNumber;
    if (busId == null || busNumber == null) return;
    final position = await Geolocator.getCurrentPosition(
      locationSettings: const LocationSettings(
        accuracy: LocationAccuracy.high,
      ),
    );
    await _onSharedPosition(position, busId, busNumber, forceUpload: true);
    if (_sharingError != null) {
      throw StateError(_sharingError!);
    }
  }

  Future<void> _onSharedPosition(
    Position position,
    int busId,
    String busNumber, {
    bool forceUpload = false,
  }) async {
    if (_sharingBusId != busId) return;
    try {
      final location = BusLocation(
        busNumber: busNumber,
        latitude: position.latitude,
        longitude: position.longitude,
        speed: position.speed * 3.6,
        accuracy: position.accuracy,
        timestamp: DateTime.now(),
        userType: UserRole.student,
        isSharedByStudent: true,
      );
      _studentLocations[busNumber] = location;
      await _saveLocations();
      notifyListeners();

      final uploaded = defaultTargetPlatform == TargetPlatform.android &&
              !kIsWeb &&
              !_initialAndroidUploadPending &&
              !forceUpload
          ? true
          : await ApiService.postPublicLocation(
              busId,
              position.latitude,
              position.longitude,
              true,
              speed: position.speed * 3.6,
            );
      if (uploaded) _initialAndroidUploadPending = false;
      _sharingError =
          uploaded ? null : 'Location is on, but the server update failed.';
      notifyListeners();
    } catch (error) {
      _sharingError = 'Location update failed: $error';
      debugPrint(_sharingError);
      notifyListeners();
    }
  }

  Future<void> _restoreStudentLocationSharing() async {
    final prefs = await SharedPreferences.getInstance();
    final busId = prefs.getInt(_sharingBusIdKey);
    final busNumber = prefs.getString(_sharingBusNumberKey);
    if (busId == null || busNumber == null) return;

    final permission = await Geolocator.checkPermission();
    if (permission == LocationPermission.denied ||
        permission == LocationPermission.deniedForever) {
      _sharingError =
          'Open the app and grant location permission to resume sharing.';
      notifyListeners();
      return;
    }
    try {
      await startStudentLocationSharing(busId: busId, busNumber: busNumber);
    } catch (error) {
      _sharingError = 'Could not resume location sharing: $error';
      debugPrint(_sharingError);
      notifyListeners();
    }
  }

  Future<void> removeLocation(String busNumber) async {
    final removedFromDriver = _driverLocations.remove(busNumber) != null;
    final removedFromStudent = _studentLocations.remove(busNumber) != null;
    if (removedFromDriver || removedFromStudent) {
      await _saveLocations();
      notifyListeners();
    }
  }

  Future<void> _loadLocations() async {
    final prefs = await SharedPreferences.getInstance();
    final driverLocationsJson = prefs.getString(_driverLocationsKey);
    if (driverLocationsJson != null) {
      try {
        final Map<String, dynamic> decoded = json.decode(driverLocationsJson);
        _driverLocations = decoded.map(
          (key, value) => MapEntry(key, BusLocation.fromJson(value)),
        );
      } catch (e) {
        debugPrint('Error loading driver locations: $e');
      }
    }
    final studentLocationsJson = prefs.getString(_studentLocationsKey);
    if (studentLocationsJson != null) {
      try {
        final Map<String, dynamic> decoded = json.decode(studentLocationsJson);
        _studentLocations = decoded.map(
          (key, value) => MapEntry(key, BusLocation.fromJson(value)),
        );
      } catch (e) {
        debugPrint('Error loading student locations: $e');
      }
    }
    notifyListeners();
  }

  Future<void> _saveLocations() async {
    final prefs = await SharedPreferences.getInstance();
    final driverLocationsJson = json.encode(
      _driverLocations.map((key, value) => MapEntry(key, value.toJson())),
    );
    await prefs.setString(_driverLocationsKey, driverLocationsJson);
    final studentLocationsJson = json.encode(
      _studentLocations.map((key, value) => MapEntry(key, value.toJson())),
    );
    await prefs.setString(_studentLocationsKey, studentLocationsJson);
  }

  BusLocation? getBestLocationForBus(String busNumber) {
    if (_driverLocations.containsKey(busNumber)) {
      return _driverLocations[busNumber];
    }
    return _studentLocations[busNumber];
  }

  /// Returns only the location for the bus that is assigned to the user.
  /// This ensures that when sharing location, only the assigned bus shows,
  /// not other buses that might be sharing locations simultaneously.
  BusLocation? getLocationsForAssignedBus(User user) {
    if (user.assignedBusId == null && user.assignedBusNumber == null) {
      return null;
    }
    final busNumber = user.assignedBusNumber ?? user.assignedBusId.toString();
    return getBestLocationForBus(busNumber);
  }

  Future<void> refreshBusLocations() async {
    await _loadLocations();
    notifyListeners();
  }

  @override
  void dispose() {
    _sharingSubscription?.cancel();
    _websocketSubscription?.cancel();
    _cleanupTimer?.cancel();
    _syncTimer?.cancel();
    _sharingRefreshTimer?.cancel();
    super.dispose();
  }
}
