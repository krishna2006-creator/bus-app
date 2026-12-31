import 'dart:async';
import 'dart:convert';
import 'dart:math' as math;
import 'package:flutter/material.dart';
import 'package:http/http.dart' as http;
import 'package:web_socket_channel/web_socket_channel.dart';
import 'package:latlong2/latlong.dart';
import 'package:geolocator/geolocator.dart';
import 'package:shared_preferences/shared_preferences.dart';
import 'package:agni_college_bus_tracker/models/prediction_models.dart';
import 'package:agni_college_bus_tracker/models/bus_location.dart';
import 'package:agni_college_bus_tracker/models/user.dart';
import 'package:agni_college_bus_tracker/services/api_service.dart';
import 'package:agni_college_bus_tracker/services/distance_calculator.dart'
    as distance;
import 'package:agni_college_bus_tracker/services/live_tracking_service.dart';
import 'package:agni_college_bus_tracker/services/latest_request_guard.dart';
import 'package:agni_college_bus_tracker/config/app_config.dart';

class StopPredictionProvider with ChangeNotifier {
  LiveTrackingService? _liveTrackingService;

  void setLiveTrackingService(LiveTrackingService service) {
    _liveTrackingService = service;
  }

  BusStop? _selectedStop;
  BusStop? _previewStop;
  List<PredictionResponse> _predictions = [];
  PredictionResponse? _prediction;
  List<BoardingConfirmation> _boardingConfirmations = [];
  BusLocation? _liveBusLocation;
  List<LatLng> _fallbackRoutePoints = [];
  String? _routeFallbackContextKey;
  LatLng? _lastRouteOrigin;
  LatLng? _activeRouteOrigin;
  String? _activeRouteContextKey;
  DateTime? _lastRouteRefreshAt;
  bool _routeRequestInProgress = false;
  bool _routeRefreshQueued = false;
  final LatestRequestGuard _routeRequestGeneration = LatestRequestGuard();
  final LatestRequestGuard _predictionRequestGeneration = LatestRequestGuard();
  String? _predictionRequestKey;
  List<BusStop> _searchResults = [];
  List<BusStop> _allStops = [];
  bool _isLoading = false;
  String? _error;
  String? _predictionNotice;
  bool _isFollowingBus = true;
  bool _isFetchingPredictions = false;
  bool _hasRoadDistance = false;
  bool _hasEtaEstimate = false;
  bool _disposed = false;

  // Live tracking data (admin-style)
  double _busDistanceKm = 0.0;
  double _busSpeedKmh = 0.0;
  int _busEtaMinutes = 0;
  String _busStatus = 'Waiting for bus...';
  bool _isBusLive = false;

  WebSocketChannel? _channel;
  Timer? _reconnectTimer;
  Timer? _predictionPollTimer;
  Timer? _routeRefreshTimer;
  static final _pollInterval = Duration(
    seconds: AppConfig.routingRefreshSeconds < 20
        ? 20
        : AppConfig.routingRefreshSeconds,
  );
  static const _routeMovementThresholdMeters = 100.0;

  BusStop? get selectedStop => _selectedStop;
  BusStop? get previewStop => _previewStop;
  List<PredictionResponse> get predictions => _predictions;
  PredictionResponse? get prediction => _prediction;
  List<BoardingConfirmation> get boardingConfirmations =>
      _boardingConfirmations;
  BoardingConfirmation? get currentBoardingConfirmation {
    final prediction = _prediction;
    if (prediction != null) {
      for (final confirmation in _boardingConfirmations) {
        if (confirmation.busId == prediction.busId &&
            confirmation.status == 'pending') {
          return confirmation;
        }
      }
    }
    for (final confirmation in _boardingConfirmations) {
      if (confirmation.status == 'pending') return confirmation;
    }
    if (prediction != null) {
      for (final confirmation in _boardingConfirmations) {
        if (confirmation.busId == prediction.busId) return confirmation;
      }
    }
    return _boardingConfirmations.isEmpty ? null : _boardingConfirmations.first;
  }

  BusLocation? get liveBusLocation => _liveBusLocation;
  List<LatLng> get routePoints {
    if (_fallbackRoutePoints.length > 1) return _fallbackRoutePoints;
    if (_previewStop != null) return const <LatLng>[];
    final predictionPoints = _prediction?.routePoints ?? const <LatLng>[];
    return predictionPoints.length > 1 ? predictionPoints : const <LatLng>[];
  }

  List<BusStop> get searchResults => _searchResults;
  List<BusStop> get allStops => _allStops;
  bool get isLoading => _isLoading;
  bool get isFollowingBus => _isFollowingBus;
  String? get error => _error;
  String? get predictionNotice => _predictionNotice;

  // Live tracking getters
  double get busDistanceKm => _busDistanceKm;
  double get busSpeedKmh => _busSpeedKmh;
  int get busEtaMinutes => _busEtaMinutes;
  String get busStatus => _busStatus;
  bool get isBusLive => _isBusLive;
  bool get hasRoadDistance => _hasRoadDistance;
  bool get hasEtaEstimate => _hasEtaEstimate;
  String get gpsStatus {
    final location = _liveBusLocation;
    if (location == null) return 'No GPS';
    final age = DateTime.now().difference(location.timestamp);
    final isLive = !age.isNegative && age.inSeconds <= 30;
    if (location.userType == UserRole.student) {
      return isLive ? 'Student live' : 'Student stale';
    }
    return isLive ? 'Live' : 'Stale';
  }

  void _setLocationFromPrediction(PredictionResponse prediction) {
    final latitude = prediction.originLatitude;
    final longitude = prediction.originLongitude;
    if (latitude == null ||
        longitude == null ||
        !_isValidCoordinate(latitude, longitude)) {
      return;
    }

    final isStudentLocation = prediction.locationSource == 'student';
    final speed = prediction.speedKmh;
    final safeSpeed =
        speed != null && speed.isFinite ? math.max(0.0, speed).toDouble() : 0.0;
    _liveBusLocation = BusLocation(
      busNumber: prediction.busNumber,
      latitude: latitude,
      longitude: longitude,
      speed: safeSpeed,
      timestamp: prediction.originTimestamp ?? DateTime.now(),
      userType: isStudentLocation ? UserRole.student : UserRole.driver,
      isSharedByStudent: isStudentLocation,
    );
    _busSpeedKmh = safeSpeed;
  }

  Future<String> _getWsUrl() async {
    final baseUrl = ApiService.baseUrl;
    final token = await ApiService.getToken();
    final wsBase = baseUrl.startsWith('https')
        ? baseUrl.replaceFirst('https', 'wss')
        : baseUrl.replaceFirst('http', 'ws');
    return token != null
        ? '$wsBase/ws/stop-prediction-live?token=$token'
        : '$wsBase/ws/stop-prediction-live';
  }

  void init() {
    _requestLocationPermission();
    _loadAllStops();
    _loadUserBoardingStop();
    _connectWebSocket();
  }

  Future<void> initAsync() async {
    await _requestLocationPermission();
    await _loadAllStops();
    await _loadUserBoardingStop();
    await _connectWebSocketAsync();
  }

  Future<void> _loadAllStops() async {
    _isLoading = true;
    _error = null;
    notifyListeners();
    try {
      final headers = await ApiService.getHeaders();
      final response = await http.get(
        Uri.parse('${ApiService.baseUrl}/stops'),
        headers: headers,
      );
      if (response.statusCode == 200) {
        final List<dynamic> data = json.decode(response.body);
        _allStops = data.map((json) => BusStop.fromJson(json)).toList();
        _searchResults = List.from(_allStops);
      } else {
        _error = "Failed to load stops: ${response.statusCode}";
        _searchResults = [];
      }
    } catch (e) {
      debugPrint("Error loading stops: $e");
      _error = "Failed to load boarding points";
      _searchResults = [];
    } finally {
      _isLoading = false;
      notifyListeners();
    }
  }

  Future<void> _loadUserBoardingStop() async {
    // 1. First try local persisted selection (survives app restarts)
    final prefs = await SharedPreferences.getInstance();
    final savedLat = prefs.getDouble('boarding_lat');
    final savedLng = prefs.getDouble('boarding_lng');
    final savedName = prefs.getString('boarding_name');

    if (savedLat != null && savedLng != null) {
      _selectedStop = BusStop(
        id: prefs.getInt('boarding_id') ?? 0,
        name: savedName ?? 'Selected Stop',
        location: LatLng(savedLat, savedLng),
      );
      if (_selectedStop != null) {
        await _fetchPredictionsForStop(_selectedStop!.id);
        _startPredictionPolling(_selectedStop!.id);
      }
      notifyListeners();
      return;
    }

    // 2. Fallback: try backend
    try {
      final boardingPoint = await ApiService.getBoardingPoint();
      if (boardingPoint != null &&
          boardingPoint['latitude'] != null &&
          boardingPoint['longitude'] != null) {
        _selectedStop = BusStop(
          id: boardingPoint['id'] ?? 0,
          name: boardingPoint['name'] ?? 'Selected Stop',
          location: LatLng(
            double.parse(boardingPoint['latitude'].toString()),
            double.parse(boardingPoint['longitude'].toString()),
          ),
        );
        if (_selectedStop != null) {
          await _persistSelection(_selectedStop!);
          await _fetchPredictionsForStop(_selectedStop!.id);
          _startPredictionPolling(_selectedStop!.id);
        }
        notifyListeners();
      }
    } catch (e) {
      debugPrint("Error loading user boarding stop: $e");
    }
  }

  Future<void> _persistSelection(BusStop stop) async {
    final prefs = await SharedPreferences.getInstance();
    await prefs.setDouble('boarding_lat', stop.location.latitude);
    await prefs.setDouble('boarding_lng', stop.location.longitude);
    await prefs.setString('boarding_name', stop.name);
    await prefs.setInt('boarding_id', stop.id);
  }

  Future<void> _requestLocationPermission() async {
    try {
      final permission = await Geolocator.checkPermission();
      if (permission == LocationPermission.denied ||
          permission == LocationPermission.deniedForever) {
        await Geolocator.requestPermission();
      }
    } catch (e) {
      debugPrint("Error requesting location permission: $e");
    }
  }

  void toggleFollowBus() {
    _isFollowingBus = !_isFollowingBus;
    notifyListeners();
  }

  Future<void> stopTracking() async {
    _predictionPollTimer?.cancel();
    _routeRefreshTimer?.cancel();
    _predictionRequestGeneration.invalidate();
    _predictionRequestKey = null;
    _isFetchingPredictions = false;
    _channel?.sink.close();
    _channel = null;
    _reconnectTimer?.cancel();

    _selectedStop = null;
    _previewStop = null;
    _predictions = [];
    _prediction = null;
    _liveBusLocation = null;
    _clearRouteFallback();
    _searchResults = List.from(_allStops);
    _error = null;
    _predictionNotice = null;
    _isFollowingBus = true;
    _isBusLive = false;
    _busDistanceKm = 0;
    _busSpeedKmh = 0;
    _busEtaMinutes = 0;
    _hasRoadDistance = false;
    _hasEtaEstimate = false;
    _busStatus = 'Waiting for bus...';

    // Clear persisted selection
    final prefs = await SharedPreferences.getInstance();
    await prefs.remove('boarding_lat');
    await prefs.remove('boarding_lng');
    await prefs.remove('boarding_name');
    await prefs.remove('boarding_id');

    try {
      await ApiService.post('/tracking/stop', {});
    } catch (e) {
      debugPrint('Error notifying backend of tracking stop: $e');
    }

    try {
      _liveTrackingService?.dispose();
    } catch (e) {
      debugPrint('Error stopping live tracking service: $e');
    }

    notifyListeners();
    debugPrint('Stop tracking: cleared all tracking state');
  }

  @override
  void dispose() {
    _disposed = true;
    _predictionRequestGeneration.invalidate();
    _routeRequestGeneration.invalidate();
    _channel?.sink.close();
    _reconnectTimer?.cancel();
    _predictionPollTimer?.cancel();
    _routeRefreshTimer?.cancel();
    super.dispose();
  }

  void _scheduleReconnect() {
    _reconnectTimer?.cancel();
    _reconnectTimer = Timer(const Duration(seconds: 5), () {
      debugPrint('Attempting WebSocket reconnection...');
      _connectWebSocket();
    });
  }

  void _connectWebSocket() {
    _channel?.sink.close();
    _connectWebSocketAsync();
  }

  Future<void> _connectWebSocketAsync() async {
    try {
      final wsUrl = await _getWsUrl();
      _channel = WebSocketChannel.connect(Uri.parse(wsUrl));
      _channel!.stream.listen(
        (message) {
          try {
            final data = json.decode(message);
            debugPrint('WebSocket Update: ${data['type']}');
            final messageType = (data['type'] as String? ?? '').toUpperCase();
            if (messageType == 'PREDICTION_UPDATE') {
              final payload = data['payload'];
              if (payload is! Map<String, dynamic>) return;
              final nextPrediction = PredictionResponse.fromJson(payload);
              if (_prediction != null &&
                  _prediction!.busId != nextPrediction.busId) {
                return;
              }
              final busChanged = _prediction != null &&
                  _prediction!.busId != nextPrediction.busId;
              if (busChanged) {
                _liveBusLocation = null;
                _clearRouteFallback();
              }
              _prediction = nextPrediction;
              _setLocationFromPrediction(nextPrediction);
              _prepareFallbackRoute();
              if (_previewStop != null || _prediction!.routePoints.length < 2) {
                unawaited(_loadFallbackRoute(force: true));
              }
              _updateRoadEstimateFromPrediction(_prediction!);
              _busStatus = _prediction!.status;
              _isBusLive = true;
              _startRouteRefreshTimer();
              notifyListeners();
            } else if (messageType == 'LOCATION_UPDATE') {
              final loc = data['payload'] ?? data['data'] ?? data;
              if (loc is! Map<String, dynamic>) return;
              final incomingBusId =
                  (loc['bus_id'] ?? loc['id'] ?? '').toString();

              if (_prediction == null ||
                  _prediction!.busId.toString() != incomingBusId) {
                return;
              }

              // Keep driver GPS authoritative while it is fresh; shared student
              // GPS is a fallback when the driver has stopped updating.
              final source = (loc['source_type'] ??
                      loc['user_type'] ??
                      loc['entity_type'] ??
                      'driver')
                  .toString()
                  .toLowerCase();
              final isStudentLocation = source == 'student';
              if (!isStudentLocation &&
                  source != 'driver' &&
                  source != 'official' &&
                  source != 'bus') {
                return;
              }
              final currentLocation = _liveBusLocation;
              if (isStudentLocation &&
                  currentLocation?.userType == UserRole.driver &&
                  DateTime.now().difference(currentLocation!.timestamp) <
                      const Duration(minutes: 2)) {
                return;
              }

              final latitude = loc['latitude'];
              final longitude = loc['longitude'];
              final speed = loc['speed'];
              if (latitude is! num ||
                  longitude is! num ||
                  !_isValidCoordinate(
                    latitude.toDouble(),
                    longitude.toDouble(),
                  )) {
                return;
              }
              final nextSpeed = speed is num && speed.isFinite
                  ? math.max(0.0, speed.toDouble()).toDouble()
                  : 0.0;
              _liveBusLocation = BusLocation(
                busNumber: (loc['bus_id'] ?? loc['id'] ?? '').toString(),
                latitude: latitude.toDouble(),
                longitude: longitude.toDouble(),
                speed: nextSpeed,
                timestamp: DateTime.now(),
                userType:
                    isStudentLocation ? UserRole.student : UserRole.driver,
                isSharedByStudent: isStudentLocation,
              );

              // Update live tracking data
              _busSpeedKmh = nextSpeed;
              _isBusLive = true;
              _loadFallbackRoute();
              notifyListeners();
            }
          } catch (e) {
            debugPrint('Error processing WebSocket message: $e');
          }
        },
        onDone: () {
          debugPrint('WebSocket closed, attempting reconnection...');
          _scheduleReconnect();
        },
        onError: (e) {
          debugPrint('WebSocket error: $e');
          _scheduleReconnect();
        },
      );
    } catch (e) {
      debugPrint('Error connecting WebSocket: $e');
      _scheduleReconnect();
    }
  }

  static bool _isValidCoordinate(double latitude, double longitude) =>
      latitude.isFinite &&
      longitude.isFinite &&
      latitude >= -90 &&
      latitude <= 90 &&
      longitude >= -180 &&
      longitude <= 180;

  void _updateRoadEstimateFromPrediction(PredictionResponse prediction) {
    if (prediction.hasRoadDistance) {
      _busDistanceKm = prediction.distanceKm;
      _hasRoadDistance = true;
    } else if (prediction.backendStatus == 'Road route unavailable') {
      _busDistanceKm = 0;
      _hasRoadDistance = false;
    }
    if (prediction.hasTravelDuration) {
      _busEtaMinutes = prediction.etaMinutes;
      _hasEtaEstimate = true;
    } else if (prediction.backendStatus == 'Road route unavailable') {
      _busEtaMinutes = 0;
      _hasEtaEstimate = false;
    }
  }

  Future<void> searchStops(String query) async {
    final trimmedQuery = query.trim();
    if (trimmedQuery.isEmpty) {
      _searchResults = List.from(_allStops);
      notifyListeners();
      return;
    }

    _isLoading = true;
    notifyListeners();

    try {
      final localResults = _allStops.where((stop) {
        return stop.name.toLowerCase().contains(trimmedQuery.toLowerCase());
      }).toList();

      List<BusStop> globalResults = [];
      if (trimmedQuery.length >= 3) {
        final url = Uri.parse(
            'https://nominatim.openstreetmap.org/search?q=${Uri.encodeComponent(trimmedQuery)}&format=json&limit=5');
        final response = await http.get(url, headers: {
          'User-Agent': 'AgniCollegeBusTracker/1.0',
        });

        if (response.statusCode == 200) {
          final List data = json.decode(response.body);
          globalResults = data.map((item) {
            return BusStop(
              id: -1,
              name: item['display_name'] ?? 'Unknown',
              location: LatLng(
                double.parse(item['lat']),
                double.parse(item['lon']),
              ),
            );
          }).toList();
        }
      }

      _searchResults = [...localResults, ...globalResults];
    } catch (e) {
      debugPrint("Search error: $e");
    } finally {
      _isLoading = false;
      notifyListeners();
    }
  }

  Future<void> searchByLocation(LatLng location) async {
    setPreviewStop(
      BusStop(
        id: -2,
        name:
            "Dropped Pin (${location.latitude.toStringAsFixed(4)}, ${location.longitude.toStringAsFixed(4)})",
        location: location,
      ),
    );
  }

  void setPreviewStop(BusStop? stop) {
    _previewStop = stop;
    _clearRouteFallback();
    notifyListeners();
    if (stop != null) unawaited(_loadFallbackRoute());
  }

  Future<void> selectStop(BusStop stop) async {
    final targetStop = stop;
    debugPrint(
        "User selected boarding point: ${targetStop.name} at ${targetStop.location.latitude}, ${targetStop.location.longitude}");

    _error = null;
    _predictionRequestGeneration.invalidate();
    _predictionRequestKey = null;
    _isFetchingPredictions = false;
    _routeRefreshTimer?.cancel();
    _predictionNotice = 'Updating bus predictions...';
    _predictions = [];
    _prediction = null;
    _liveBusLocation = null;
    _clearRouteFallback();
    _isBusLive = false;
    _busDistanceKm = 0;
    _busSpeedKmh = 0;
    _busEtaMinutes = 0;
    _hasRoadDistance = false;
    _hasEtaEstimate = false;
    _busStatus = 'Updating predictions...';
    _isLoading = true;
    notifyListeners();

    try {
      bool success;
      if (stop.id < 0) {
        success = await ApiService.setBoardingPointByCoordinates(
            targetStop.location.latitude, targetStop.location.longitude);
      } else {
        success = await ApiService.updateUserBoardingStop(targetStop.id);
      }

      if (success) {
        _error = null;
        _selectedStop = targetStop;
        _previewStop = null;
        _searchResults = [];
        // Persist locally so it survives app restarts
        await _persistSelection(targetStop);
        await _fetchPredictionsForStop(targetStop.id);
        _startPredictionPolling(targetStop.id);

        if (_prediction != null && _liveTrackingService != null) {
          await _liveTrackingService!.pinBus(
            "me",
            _prediction!.busId.toString(),
            targetStop.id.toString(),
          );
        }
      } else {
        _error = "Failed to update stop";
      }
    } catch (e) {
      debugPrint('Exception selecting boarding stop: $e');
      _error = "Connection error";
    } finally {
      _isLoading = false;
      notifyListeners();
    }
  }

  void clearSelection() {
    _predictionPollTimer?.cancel();
    _routeRefreshTimer?.cancel();
    _predictionRequestGeneration.invalidate();
    _predictionRequestKey = null;
    _isFetchingPredictions = false;
    _selectedStop = null;
    _previewStop = null;
    _predictions = [];
    _prediction = null;
    _clearRouteFallback();
    _searchResults = List.from(_allStops);
    _liveBusLocation = null;
    _error = null;
    _isBusLive = false;
    _busDistanceKm = 0;
    _busSpeedKmh = 0;
    _busEtaMinutes = 0;
    _hasRoadDistance = false;
    _hasEtaEstimate = false;
    _busStatus = 'Waiting for bus...';
    _predictionNotice = null;
    notifyListeners();
  }

  Future<void> refreshPredictions() async {
    if (_selectedStop == null) return;
    await _fetchPredictionsForStop(_selectedStop!.id);
  }

  Future<void> refreshBoardingConfirmations() async {
    try {
      final data = await ApiService.getBoardingConfirmations();
      _boardingConfirmations = data
          .map((item) =>
              BoardingConfirmation.fromJson(item as Map<String, dynamic>))
          .toList();
      notifyListeners();
    } catch (e) {
      debugPrint('Unable to refresh boarding confirmations: $e');
    }
  }

  Future<void> confirmBoarding(int busId, String status) async {
    final data = await ApiService.confirmBoarding(busId, status);
    final confirmation = BoardingConfirmation.fromJson(data);
    _boardingConfirmations = [
      for (final existing in _boardingConfirmations)
        if (existing.busId != confirmation.busId) existing,
      confirmation,
    ];
    notifyListeners();
  }

  void _startPredictionPolling(int stopId) {
    _predictionPollTimer?.cancel();
    _predictionPollTimer = Timer.periodic(_pollInterval, (_) async {
      if (_selectedStop == null || _selectedStop!.id != stopId) {
        _predictionPollTimer?.cancel();
        return;
      }
      await _fetchPredictionsForStop(stopId);
    });
  }

  Future<void> _fetchPredictionsForStop(int stopId) async {
    final stop = _selectedStop;
    if (_disposed || stop == null || stop.id != stopId) return;
    final requestKey = '$stopId:${stop.location.latitude}:'
        '${stop.location.longitude}';
    if (_isFetchingPredictions && _predictionRequestKey == requestKey) return;
    final requestGeneration = _predictionRequestGeneration.begin();
    _predictionRequestKey = requestKey;
    _isFetchingPredictions = true;
    _isLoading = true;
    notifyListeners();

    try {
      final pinnedBuses = await _getPinnedBuses();
      if (_disposed ||
          !_predictionRequestGeneration.isCurrent(requestGeneration)) {
        return;
      }
      final normalizedPinned =
          pinnedBuses.map((number) => number.trim().toLowerCase()).toSet();
      if (normalizedPinned.isEmpty) {
        _predictions = [];
        _prediction = null;
        _clearRouteFallback();
        _isBusLive = false;
        _busDistanceKm = 0;
        _busEtaMinutes = 0;
        _hasRoadDistance = false;
        _hasEtaEstimate = false;
        _busStatus = 'Pin a bus to see its ETA';
        _predictionNotice = 'Pin a bus to see its live ETA.';
        return;
      }

      final uri = Uri.parse('${ApiService.baseUrl}/stops/predictions').replace(
        queryParameters: {
          'latitude': stop.location.latitude.toStringAsPrecision(10),
          'longitude': stop.location.longitude.toStringAsPrecision(10),
        },
      );
      final response = await http
          .get(uri, headers: await ApiService.getHeaders())
          .timeout(const Duration(seconds: 20));
      if (_disposed ||
          !_predictionRequestGeneration.isCurrent(requestGeneration)) {
        return;
      }

      if (response.statusCode == 200 && response.body.isNotEmpty) {
        final List<dynamic> data = json.decode(response.body);
        var allPredictions = data
            .map((json) =>
                PredictionResponse.fromJson(json as Map<String, dynamic>))
            .toList();

        // Filter to pinned buses after asking the backend for routes to this
        // exact boarding coordinate; stop-to-bus database links may be stale.
        allPredictions = allPredictions
            .where((p) =>
                normalizedPinned.contains(p.busNumber.trim().toLowerCase()))
            .toList();

        _predictions = allPredictions;
        _predictions.sort((a, b) {
          final availability = (a.hasTravelDuration ? 0 : 1)
              .compareTo(b.hasTravelDuration ? 0 : 1);
          return availability != 0
              ? availability
              : a.etaMinutes.compareTo(b.etaMinutes);
        });

        if (_predictions.isNotEmpty) {
          final currentBusId = _prediction?.busId;
          PredictionResponse? matchingCurrentBus;
          if (currentBusId != null) {
            for (final item in _predictions) {
              if (item.busId == currentBusId) {
                matchingCurrentBus = item;
                break;
              }
            }
          }
          if (currentBusId != null && matchingCurrentBus == null) {
            _isBusLive = false;
            _busStatus = 'Assigned bus unavailable';
            _predictionNotice =
                'Waiting for the assigned bus to share its location.';
            return;
          }
          final candidate = matchingCurrentBus ?? _predictions.first;
          final keepCollegePhase = _prediction?.busId == candidate.busId &&
              _prediction!.isToCollege &&
              !candidate.isToCollege;
          if (!keepCollegePhase) _prediction = candidate;
          _setLocationFromPrediction(_prediction!);
          _prepareFallbackRoute();
          if (_previewStop != null || _prediction!.routePoints.length < 2) {
            unawaited(_loadFallbackRoute(force: true));
          }
          _updateRoadEstimateFromPrediction(_prediction!);
          _busStatus = _prediction!.status;
          _isBusLive = true;
          _predictionNotice = null;
          _startRouteRefreshTimer();
        } else if (_prediction != null) {
          _isBusLive = false;
          _busStatus = 'Assigned bus unavailable';
          _predictionNotice =
              'Waiting for the assigned bus to share its location.';
        } else {
          _prediction = null;
          _clearRouteFallback();
          _isBusLive = false;
          _busDistanceKm = 0;
          _busSpeedKmh = 0;
          _busEtaMinutes = 0;
          _hasRoadDistance = false;
          _hasEtaEstimate = false;
          _busStatus = 'Waiting for pinned bus';
          _predictionNotice =
              'No pinned bus is sharing a live location right now.';
        }
      } else {
        debugPrint(
            'Prediction request failed: ${response.statusCode} ${response.body}');
        _predictions = [];
        _prediction = null;
        _clearRouteFallback();
        _isBusLive = false;
        _busDistanceKm = 0;
        _busSpeedKmh = 0;
        _busEtaMinutes = 0;
        _hasRoadDistance = false;
        _hasEtaEstimate = false;
        _busStatus = 'No live buses';
        _predictionNotice = 'No buses are sharing live locations right now.';
      }
    } catch (e) {
      debugPrint("Error fetching predictions for stop $stopId: $e");
      if (!_disposed &&
          _predictionRequestGeneration.isCurrent(requestGeneration) &&
          _prediction == null) {
        _predictions = [];
        _clearRouteFallback();
        _isBusLive = false;
        _busDistanceKm = 0;
        _busSpeedKmh = 0;
        _busEtaMinutes = 0;
        _hasRoadDistance = false;
        _hasEtaEstimate = false;
        _busStatus = 'Prediction unavailable';
        _predictionNotice =
            'Could not update bus predictions. Check your connection and try again.';
      }
    } finally {
      if (_predictionRequestGeneration.isCurrent(requestGeneration)) {
        _isFetchingPredictions = false;
        _predictionRequestKey = null;
        _isLoading = false;
        if (!_disposed) {
          notifyListeners();
          unawaited(refreshBoardingConfirmations());
        }
      }
    }
  }

  void _clearRouteFallback() {
    _fallbackRoutePoints = [];
    _routeFallbackContextKey = null;
    _lastRouteOrigin = null;
    _lastRouteRefreshAt = null;
    _routeRefreshQueued = false;
    _routeRequestGeneration.invalidate();
  }

  void _prepareFallbackRoute() {
    if (_prediction == null) {
      _clearRouteFallback();
      return;
    }
    final nextContext = _fallbackRouteKey();
    if (_routeFallbackContextKey != null &&
        _routeFallbackContextKey != nextContext) {
      _fallbackRoutePoints = [];
      _routeFallbackContextKey = null;
      _lastRouteOrigin = null;
      _lastRouteRefreshAt = null;
      _routeRequestGeneration.invalidate();
    }
  }

  String? _fallbackRouteKey() {
    final stop = _previewStop ?? _selectedStop;
    final prediction = _prediction;
    if (stop == null || prediction == null) return null;
    final destination = _routeDestination(prediction, stop);
    return '${prediction.busId}:${stop.id}:${prediction.isToCollege}:'
        '${prediction.locationSource}:'
        '${destination.latitude.toStringAsFixed(6)}:'
        '${destination.longitude.toStringAsFixed(6)}';
  }

  LatLng? _fallbackRouteOrigin(PredictionResponse prediction) {
    final location = _liveBusLocation;
    final expectedUserType = prediction.locationSource == 'student'
        ? UserRole.student
        : UserRole.driver;
    if (location != null &&
        !DateTime.now().difference(location.timestamp).isNegative &&
        DateTime.now().difference(location.timestamp) <=
            const Duration(minutes: 2) &&
        location.userType == expectedUserType &&
        (location.busNumber == prediction.busNumber ||
            location.busNumber == prediction.busId.toString())) {
      return LatLng(location.latitude, location.longitude);
    }
    final latitude = prediction.originLatitude;
    final longitude = prediction.originLongitude;
    final originAge = prediction.originTimestamp == null
        ? null
        : DateTime.now().difference(prediction.originTimestamp!);
    if (latitude != null &&
        longitude != null &&
        _isValidCoordinate(latitude, longitude) &&
        (originAge == null ||
            (!originAge.isNegative &&
                originAge <= const Duration(minutes: 2)))) {
      return LatLng(latitude, longitude);
    }
    return prediction.routePoints.length > 1
        ? prediction.routePoints.first
        : null;
  }

  LatLng _routeDestination(PredictionResponse prediction, BusStop stop) {
    if (_previewStop == null && prediction.isToCollege) {
      return const LatLng(
        AppConfig.collegeLatitude,
        AppConfig.collegeLongitude,
      );
    }
    return stop.location;
  }

  void _startRouteRefreshTimer() {
    if (_routeRefreshTimer?.isActive == true) return;
    final seconds = AppConfig.routingRefreshSeconds < 1
        ? 1
        : AppConfig.routingRefreshSeconds;
    _routeRefreshTimer = Timer.periodic(Duration(seconds: seconds), (_) {
      if (_prediction != null && _fallbackRouteOrigin(_prediction!) != null) {
        unawaited(_loadFallbackRoute(force: true));
      }
    });
  }

  Future<void> _loadFallbackRoute({bool force = false}) async {
    if (_disposed) return;
    final key = _fallbackRouteKey();
    final stop = _previewStop ?? _selectedStop;
    final prediction = _prediction;
    if (key == null || stop == null || prediction == null) return;
    if (_previewStop == null && prediction.routePoints.length > 1) return;
    final origin = _fallbackRouteOrigin(prediction);
    if (origin == null ||
        !_isValidCoordinate(origin.latitude, origin.longitude)) {
      return;
    }
    if (_routeRequestInProgress) {
      final activeOrigin = _activeRouteOrigin;
      if (_activeRouteContextKey != key ||
          (activeOrigin != null &&
              Geolocator.distanceBetween(
                    activeOrigin.latitude,
                    activeOrigin.longitude,
                    origin.latitude,
                    origin.longitude,
                  ) >=
                  _routeMovementThresholdMeters)) {
        _routeRefreshQueued = true;
      }
      return;
    }
    final shouldRefresh = force ||
        _fallbackRoutePoints.length < 2 ||
        _lastRouteRefreshAt == null ||
        DateTime.now().difference(_lastRouteRefreshAt!) >=
            AppConfig.routingRefreshInterval ||
        (_lastRouteOrigin != null &&
            Geolocator.distanceBetween(
                  _lastRouteOrigin!.latitude,
                  _lastRouteOrigin!.longitude,
                  origin.latitude,
                  origin.longitude,
                ) >=
                _routeMovementThresholdMeters);
    if (!shouldRefresh) return;

    final destination = _routeDestination(prediction, stop);
    final generation = _routeRequestGeneration.begin();
    _routeRequestInProgress = true;
    _activeRouteOrigin = origin;
    _activeRouteContextKey = key;
    try {
      final route = await distance.DistanceCalculator.getRoadRoute(
        origin.latitude,
        origin.longitude,
        destination.latitude,
        destination.longitude,
      );
      if (_disposed ||
          !_routeRequestGeneration.isCurrent(generation) ||
          _fallbackRouteKey() != key ||
          route == null) {
        return;
      }

      final latestOrigin =
          _prediction == null ? null : _fallbackRouteOrigin(_prediction!);
      if (latestOrigin != null &&
          Geolocator.distanceBetween(
                origin.latitude,
                origin.longitude,
                latestOrigin.latitude,
                latestOrigin.longitude,
              ) >=
              _routeMovementThresholdMeters) {
        _routeRefreshQueued = true;
        return;
      }

      _fallbackRoutePoints = route.points;
      _routeFallbackContextKey = key;
      _lastRouteOrigin = origin;
      _lastRouteRefreshAt = DateTime.now();
      _busDistanceKm = route.distanceKm;
      _busEtaMinutes = route.durationMinutes;
      _hasRoadDistance = true;
      _hasEtaEstimate = route.durationMinutes > 0 || route.distanceKm <= 0;
      _busStatus = prediction.isToCollege
          ? prediction.status
          : route.distanceKm < 0.25
              ? 'Bus Arriving'
              : 'Bus Approaching';
      notifyListeners();
    } catch (error) {
      debugPrint('Unable to refresh live OSRM route: $error');
    } finally {
      _routeRequestInProgress = false;
      _activeRouteOrigin = null;
      _activeRouteContextKey = null;
      if (_routeRefreshQueued && !_disposed) {
        _routeRefreshQueued = false;
        Timer.run(() => unawaited(_loadFallbackRoute(force: true)));
      }
    }
  }

  // Helper to get pinned buses from SharedPreferences (persisted by AuthService)
  Future<List<String>> _getPinnedBuses() async {
    try {
      final prefs = await SharedPreferences.getInstance();
      final currentUserJson = prefs.getString('currentUser');
      if (currentUserJson != null) {
        final userData = json.decode(currentUserJson);
        final pinned = userData['pinnedBuses'];
        if (pinned is List) {
          return pinned.map((e) => e.toString()).toList();
        }
      }
    } catch (e) {
      debugPrint('Error reading pinned buses: $e');
    }
    return [];
  }
}
