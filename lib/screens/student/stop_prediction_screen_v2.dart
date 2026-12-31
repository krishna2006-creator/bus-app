import 'package:flutter/material.dart';
import 'dart:async';
import 'package:flutter_map/flutter_map.dart';
import 'package:latlong2/latlong.dart';
import 'package:geolocator/geolocator.dart';
import 'package:provider/provider.dart';
import 'package:agni_college_bus_tracker/models/prediction_models.dart';
import 'package:agni_college_bus_tracker/providers/stop_prediction_provider.dart';
import 'package:agni_college_bus_tracker/services/live_tracking_service.dart';
import 'package:agni_college_bus_tracker/services/location_service.dart';
import 'package:agni_college_bus_tracker/config/app_config.dart';
import 'package:agni_college_bus_tracker/widgets/animated_bus_marker_layer.dart';

/// Flutter Map based Stop Prediction Screen - Google Maps style
/// Full screen map with floating search, markers, and bottom sheet UI
class StopPredictionScreenV2 extends StatefulWidget {
  const StopPredictionScreenV2({super.key});

  @override
  State<StopPredictionScreenV2> createState() => _StopPredictionScreenV2State();
}

class _StopPredictionScreenV2State extends State<StopPredictionScreenV2> {
  late MapController _mapController;
  final TextEditingController _searchController = TextEditingController();
  final FocusNode _searchFocus = FocusNode();
  Timer? _debounce;
  StopPredictionProvider? _predictionProvider;
  String? _lastFittedRouteKey;
  int? _confirmingBoardingBusId;

  bool _isSearchFocused = false;

  final LatLng _initialCenter =
      LatLng(AppConfig.collegeLatitude, AppConfig.collegeLongitude);
  final double _zoomLevel = 14.0;

  @override
  void initState() {
    super.initState();
    _mapController = MapController();
    _searchController.addListener(_onSearchChanged);
    _searchFocus.addListener(_onSearchFocusChanged);

    // Initialize stop prediction provider
    Future.microtask(() {
      if (!mounted) return;
      final provider = context.read<StopPredictionProvider>();
      _predictionProvider = provider;
      provider.addListener(_fitPredictionRoute);
      unawaited(
        context.read<LocationService>().fetchAllLatestLocations(),
      );
      final liveTracking = context.read<LiveTrackingService>();
      provider.setLiveTrackingService(liveTracking);
      provider.initAsync();
    });
  }

  @override
  void dispose() {
    _predictionProvider?.removeListener(_fitPredictionRoute);
    _searchController.dispose();
    _searchFocus.dispose();
    _mapController.dispose();
    _debounce?.cancel();
    super.dispose();
  }

  void _onSearchChanged() {
    if (_debounce?.isActive ?? false) _debounce!.cancel();
    _debounce = Timer(const Duration(milliseconds: 300), () {
      if (mounted) {
        setState(() {}); // Refresh UI state for clear button visibility
        final provider = context.read<StopPredictionProvider>();
        provider.searchStops(_searchController.text);

        // Auto-zoom to fit search results if we have matches
        if (provider.searchResults.isNotEmpty &&
            _searchController.text.isNotEmpty) {
          _fitSearchMarkers(provider.searchResults);
        }
      }
    });
  }

  Future<void> _confirmBoarding(
    StopPredictionProvider provider,
    BoardingConfirmation confirmation,
    String status,
  ) async {
    if (_confirmingBoardingBusId != null) return;
    setState(() => _confirmingBoardingBusId = confirmation.busId);
    try {
      await provider.confirmBoarding(confirmation.busId, status);
      if (mounted) {
        ScaffoldMessenger.of(context).showSnackBar(
          SnackBar(
            content: Text(
              status == 'boarded'
                  ? 'Boarded status confirmed for today.'
                  : 'Missed status confirmed for today.',
            ),
          ),
        );
      }
    } catch (e) {
      if (mounted) {
        ScaffoldMessenger.of(context).showSnackBar(
          SnackBar(
            content: Text(e.toString().replaceFirst('Exception: ', '')),
          ),
        );
      }
    } finally {
      if (mounted) setState(() => _confirmingBoardingBusId = null);
    }
  }

  void _fitSearchMarkers(List<BusStop> stops) {
    if (stops.isEmpty) return;

    final points = stops.map((s) => s.location).toList();
    final bounds = LatLngBounds.fromPoints(points);

    _mapController.fitCamera(
      CameraFit.bounds(
        bounds: bounds,
        padding:
            const EdgeInsets.only(top: 100, left: 50, right: 50, bottom: 250),
      ),
    );
  }

  void _fitPredictionRoute() {
    final stop = _predictionProvider?.selectedStop;
    final prediction = _predictionProvider?.prediction;
    final routePoints = _predictionProvider?.routePoints ?? const [];
    if (stop == null || prediction == null || routePoints.length < 2) {
      return;
    }

    final routeKey =
        '${prediction.busId}:${stop.location.latitude}:${stop.location.longitude}';
    if (_lastFittedRouteKey == routeKey) return;
    _lastFittedRouteKey = routeKey;

    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted) return;
      final bounds = LatLngBounds.fromPoints([
        ...routePoints,
        stop.location,
      ]);
      _mapController.fitCamera(
        CameraFit.bounds(
          bounds: bounds,
          padding: const EdgeInsets.only(
            top: 110,
            left: 48,
            right: 48,
            bottom: 280,
          ),
        ),
      );
    });
  }

  void _onSearchFocusChanged() {
    setState(() {
      _isSearchFocused = _searchFocus.hasFocus;
    });
  }

  void _selectStop(BusStop stop) {
    _lastFittedRouteKey = null;
    final provider = context.read<StopPredictionProvider>();
    provider.setPreviewStop(stop);
    _searchController.text = stop.name; // Keep the name in the bar for context
    _searchFocus.unfocus();
    setState(() => _isSearchFocused = false);

    // Move camera to stop
    _mapController.move(stop.location, 17);
  }

  Future<void> _confirmSelection() async {
    final provider = context.read<StopPredictionProvider>();
    final previewStop = provider.previewStop;

    if (previewStop != null) {
      await provider.selectStop(previewStop);
      if (!mounted) return;
      if (provider.error == null) {
        ScaffoldMessenger.of(context).showSnackBar(
          SnackBar(
            content: Text('Boarding stop set: ${previewStop.name}'),
            duration: const Duration(seconds: 2),
          ),
        );
      } else {
        ScaffoldMessenger.of(context).showSnackBar(
          SnackBar(
            content: Text('Unable to set boarding stop: ${provider.error}'),
            duration: const Duration(seconds: 3),
          ),
        );
      }
    }
  }

  void _changeStop() {
    _lastFittedRouteKey = null;
    final provider = context.read<StopPredictionProvider>();
    _searchController.clear();
    provider.clearSelection();
    _searchFocus.requestFocus();
  }

  Widget _buildLiveInfo(String label, String value, {Color? color}) {
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Text(
          label,
          style: TextStyle(
            fontSize: 11,
            color: Colors.grey[600],
          ),
        ),
        const SizedBox(height: 2),
        Text(
          value,
          style: TextStyle(
            fontSize: 14,
            fontWeight: FontWeight.bold,
            color: color ?? Colors.black87,
          ),
        ),
      ],
    );
  }

  void _centerToCurrentLocation() async {
    try {
      final position = await Geolocator.getCurrentPosition(
        locationSettings:
            const LocationSettings(accuracy: LocationAccuracy.high),
      );

      _mapController.move(
        LatLng(position.latitude, position.longitude),
        17,
      );
    } catch (e) {
      debugPrint('Error getting location: $e');
    }
  }

  List<Marker> _buildMarkers(StopPredictionProvider provider) {
    final selectedStop = provider.selectedStop;
    final previewStop = provider.previewStop;

    List<Marker> markers = [];

    // College marker
    markers.add(
      Marker(
        width: 80,
        height: 80,
        point: LatLng(AppConfig.collegeLatitude, AppConfig.collegeLongitude),
        child: Tooltip(
          message: 'College',
          child: Icon(Icons.school, color: Colors.red, size: 32),
        ),
      ),
    );

    // Selected stop marker
    if (selectedStop != null) {
      markers.add(
        Marker(
          width: 80,
          height: 80,
          point: selectedStop.location,
          child: Tooltip(
            message: selectedStop.name,
            child: Icon(Icons.location_on, color: Colors.green, size: 32),
          ),
        ),
      );
    }

    // Preview stop marker
    if (previewStop != null) {
      final isExternal = previewStop.id < 0;
      markers.add(
        Marker(
          width: 80,
          height: 80,
          point: previewStop.location,
          child: Tooltip(
            message: previewStop.name,
            child: Icon(
              Icons.location_on,
              color: isExternal ? Colors.orange : Colors.blue,
              size: isExternal ? 40 : 32,
            ),
          ),
        ),
      );
    }

    // Search Result Markers (Secondary markers) - Always show current search results
    for (var stop in provider.searchResults) {
      // Skip if this is the active/preview stop (already has a primary marker)
      if (stop.id == selectedStop?.id || stop.id == previewStop?.id) continue;

      markers.add(
        Marker(
          width: 40,
          height: 40,
          point: stop.location,
          child: GestureDetector(
            onTap: () => _selectStop(stop),
            child: Tooltip(
              message: stop.name,
              child:
                  const Icon(Icons.location_on, color: Colors.grey, size: 28),
            ),
          ),
        ),
      );
    }

    return markers;
  }

  @override
  Widget build(BuildContext context) {
    return Consumer<StopPredictionProvider>(
      builder: (context, provider, _) {
        final locationService = context.watch<LocationService>();
        final selectedStop = provider.selectedStop;
        final previewStop = provider.previewStop;
        final prediction = provider.prediction;
        final routePoints = provider.routePoints;
        final boardingConfirmation = provider.currentBoardingConfirmation;
        final activeStop = selectedStop ?? previewStop;
        final studentLocationCandidates = locationService
            .studentLocations.values
            .where((location) {
          final age = DateTime.now().difference(location.timestamp);
          final matchesSelectedBus = prediction == null ||
              location.busNumber == prediction.busNumber ||
              location.busNumber == prediction.busId.toString();
          return matchesSelectedBus &&
              !age.isNegative &&
              age <= const Duration(minutes: 2);
        }).toList()
          ..sort(
              (first, second) => second.timestamp.compareTo(first.timestamp));
        final studentLocation = studentLocationCandidates.isEmpty
            ? null
            : studentLocationCandidates.first;
        final routeUsesStudentGps = prediction?.locationSource == 'student';
        final originLatitude = prediction?.originLatitude;
        final originLongitude = prediction?.originLongitude;
        final originTimestamp = prediction?.originTimestamp;
        final predictedStudentLocationAge = originTimestamp == null
            ? null
            : DateTime.now().difference(originTimestamp);
        final predictedStudentPosition = routeUsesStudentGps &&
                originLatitude != null &&
                originLongitude != null &&
                (predictedStudentLocationAge == null ||
                    (!predictedStudentLocationAge.isNegative &&
                        predictedStudentLocationAge <=
                            const Duration(minutes: 2))) &&
                originLatitude >= -90 &&
                originLatitude <= 90 &&
                originLongitude >= -180 &&
                originLongitude <= 180
            ? LatLng(originLatitude, originLongitude)
            : null;
        final studentLocationPoint = studentLocation != null
            ? LatLng(studentLocation.latitude, studentLocation.longitude)
            : predictedStudentPosition;
        final studentSharedSpeed =
            studentLocation?.speed ?? prediction?.speedKmh;
        final serviceBusLocation = prediction == null || routeUsesStudentGps
            ? null
            : locationService.driverLocations[prediction.busNumber];
        final serviceBusLocationAge = serviceBusLocation == null
            ? null
            : DateTime.now().difference(serviceBusLocation.timestamp);
        final providerBusLocation = routeUsesStudentGps ||
                provider.liveBusLocation?.isSharedByStudent == true
            ? null
            : provider.liveBusLocation;
        final providerBusLocationAge = providerBusLocation == null
            ? null
            : DateTime.now().difference(providerBusLocation.timestamp);
        final busLocation = providerBusLocationAge != null &&
                !providerBusLocationAge.isNegative &&
                providerBusLocationAge <= const Duration(seconds: 45)
            ? providerBusLocation
            : serviceBusLocationAge != null &&
                    !serviceBusLocationAge.isNegative &&
                    serviceBusLocationAge <= const Duration(seconds: 45)
                ? serviceBusLocation
                : null;
        final busGpsStatus = routeUsesStudentGps
            ? studentLocation == null
                ? 'Student GPS'
                : 'Student live'
            : busLocation == null
                ? provider.gpsStatus
                : DateTime.now().difference(busLocation.timestamp) <=
                        const Duration(seconds: 30)
                    ? 'Live'
                    : 'Stale';

        return Scaffold(
          body: Stack(
            children: [
              // Full Screen Map
              FlutterMap(
                mapController: _mapController,
                options: MapOptions(
                  onLongPress: (tapPos, point) {
                    context
                        .read<StopPredictionProvider>()
                        .searchByLocation(point);
                  },
                  initialCenter: _initialCenter,
                  initialZoom: _zoomLevel,
                  maxZoom: 19.0,
                  minZoom: 5.0,
                ),
                children: [
                  TileLayer(
                    urlTemplate:
                        'https://tile.openstreetmap.org/{z}/{x}/{y}.png',
                    userAgentPackageName: 'com.busapp.victory',
                  ),
                  if (routePoints.length > 1)
                    PolylineLayer(
                      polylines: [
                        Polyline(
                          points: routePoints,
                          color: Colors.white,
                          strokeWidth: 9,
                        ),
                        Polyline(
                          points: routePoints,
                          color: Colors.blue,
                          strokeWidth: 5,
                        ),
                      ],
                    ),
                  MarkerLayer(
                    markers: _buildMarkers(provider),
                  ),
                  if (busLocation case final markerLocation?)
                    AnimatedBusMarkerLayer(
                      positions: [
                        BusMarkerPosition(
                          id: 'prediction:${markerLocation.busNumber}',
                          point: LatLng(markerLocation.latitude,
                              markerLocation.longitude),
                          tooltip: 'Bus ${markerLocation.busNumber}',
                        ),
                      ],
                    ),
                  if (studentLocationPoint case final point?)
                    MarkerLayer(
                      markers: [
                        Marker(
                          width: 54,
                          height: 54,
                          point: point,
                          child: const Tooltip(
                            message: 'Student-shared location',
                            child: Icon(
                              Icons.person_pin_circle_rounded,
                              color: Colors.deepPurple,
                              size: 42,
                            ),
                          ),
                        ),
                      ],
                    ),
                ],
              ),

              // Error Notification Overlay
              if (provider.error != null)
                Positioned(
                  top: 100,
                  left: 20,
                  right: 20,
                  child: Container(
                    padding: const EdgeInsets.all(12),
                    decoration: BoxDecoration(
                      color: Colors.red.withValues(alpha: 0.9),
                      borderRadius: BorderRadius.circular(8),
                    ),
                    child: Text(
                      provider.error!,
                      style: const TextStyle(
                          color: Colors.white, fontWeight: FontWeight.bold),
                      textAlign: TextAlign.center,
                    ),
                  ),
                ),

              // Search Bar (Top)
              Positioned(
                top: 16,
                left: 16,
                right: 16,
                child: SafeArea(
                  child: Container(
                    decoration: BoxDecoration(
                      color: Colors.white,
                      borderRadius: BorderRadius.circular(50),
                      boxShadow: [
                        BoxShadow(
                          color: Colors.black.withValues(alpha: 0.1),
                          blurRadius: 8,
                          offset: const Offset(0, 2),
                        ),
                      ],
                    ),
                    child: TextField(
                      controller: _searchController,
                      focusNode: _searchFocus,
                      decoration: InputDecoration(
                        hintText: 'Search stop or long-press map...',
                        border: InputBorder.none,
                        prefixIcon: const Icon(Icons.search),
                        suffixIcon: provider.isLoading
                            ? const Padding(
                                padding: EdgeInsets.all(12),
                                child: SizedBox(
                                    width: 20,
                                    height: 20,
                                    child: CircularProgressIndicator(
                                        strokeWidth: 2)),
                              )
                            : _searchController.text.isNotEmpty
                                ? IconButton(
                                    icon: const Icon(Icons.close),
                                    onPressed: () {
                                      _searchController.clear();
                                      provider.searchStops('');
                                      setState(() => _isSearchFocused = false);
                                    },
                                  )
                                : null,
                        contentPadding: const EdgeInsets.symmetric(
                          horizontal: 20,
                          vertical: 12,
                        ),
                      ),
                    ),
                  ),
                ),
              ),

              // Search Results Dropdown
              if (_isSearchFocused &&
                  provider.searchResults.isNotEmpty &&
                  (_searchController.text.isNotEmpty ||
                      provider.searchResults.length !=
                          provider.allStops.length))
                Positioned(
                  top: 80,
                  left: 16,
                  right: 16,
                  child: Container(
                    decoration: BoxDecoration(
                      color: Colors.white,
                      borderRadius: BorderRadius.circular(12),
                      boxShadow: [
                        BoxShadow(
                          color: Colors.black.withValues(alpha: 0.15),
                          blurRadius: 12,
                        ),
                      ],
                    ),
                    constraints: const BoxConstraints(maxHeight: 400),
                    child: ListView.builder(
                      shrinkWrap: true,
                      itemCount: provider.searchResults.length,
                      itemBuilder: (context, index) {
                        final stop = provider.searchResults[index];
                        return Material(
                          child: ListTile(
                            leading: Icon(
                              Icons.location_on,
                              color: stop.id == activeStop?.id
                                  ? Colors.blue
                                  : Colors.grey,
                            ),
                            title: Text(
                              stop.name,
                              style: const TextStyle(
                                fontWeight: FontWeight.w500,
                              ),
                            ),
                            subtitle: Text(
                              '${stop.location.latitude.toStringAsFixed(4)}, '
                              '${stop.location.longitude.toStringAsFixed(4)}',
                              style: const TextStyle(fontSize: 11),
                            ),
                            onTap: () => _selectStop(stop),
                          ),
                        );
                      },
                    ),
                  ),
                ),

              // Current Location Button
              Positioned(
                right: 16,
                bottom: 100,
                child: FloatingActionButton(
                  mini: true,
                  backgroundColor: Colors.blue,
                  onPressed: _centerToCurrentLocation,
                  child: const Icon(Icons.my_location),
                ),
              ),

              // Bottom Sheet - Stop Details & Actions
              if (activeStop != null && !_isSearchFocused)
                Positioned(
                  bottom: 0,
                  left: 0,
                  right: 0,
                  child: Container(
                    decoration: const BoxDecoration(
                      color: Colors.white,
                      borderRadius: BorderRadius.only(
                        topLeft: Radius.circular(20),
                        topRight: Radius.circular(20),
                      ),
                      boxShadow: [
                        BoxShadow(
                          color: Colors.black12,
                          blurRadius: 10,
                          offset: Offset(0, -2),
                        ),
                      ],
                    ),
                    child: Padding(
                      padding: const EdgeInsets.all(20),
                      child: Column(
                        mainAxisSize: MainAxisSize.min,
                        crossAxisAlignment: CrossAxisAlignment.start,
                        children: [
                          // Handle bar
                          Center(
                            child: Container(
                              width: 40,
                              height: 4,
                              decoration: BoxDecoration(
                                color: Colors.grey[300],
                                borderRadius: BorderRadius.circular(2),
                              ),
                            ),
                          ),
                          const SizedBox(height: 16),

                          // Stop name and distance
                          Row(
                            children: [
                              Container(
                                padding: const EdgeInsets.all(10),
                                decoration: BoxDecoration(
                                  color: Colors.blue.withValues(alpha: 0.1),
                                  borderRadius: BorderRadius.circular(8),
                                ),
                                child: const Icon(
                                  Icons.location_on,
                                  color: Colors.blue,
                                ),
                              ),
                              const SizedBox(width: 12),
                              Expanded(
                                child: Column(
                                  crossAxisAlignment: CrossAxisAlignment.start,
                                  children: [
                                    Text(
                                      activeStop.name,
                                      style: const TextStyle(
                                        fontSize: 18,
                                        fontWeight: FontWeight.bold,
                                      ),
                                    ),
                                    if (provider.hasRoadDistance)
                                      Text(
                                        '${provider.busDistanceKm.toStringAsFixed(1)} km by road',
                                        style: TextStyle(
                                          fontSize: 14,
                                          color: Colors.grey[600],
                                        ),
                                      ),
                                  ],
                                ),
                              ),
                            ],
                          ),

                          // Live Tracking Info (admin-style: distance, speed, ETA)
                          const SizedBox(height: 16),
                          Container(
                            padding: const EdgeInsets.all(12),
                            decoration: BoxDecoration(
                              color: provider.isBusLive
                                  ? Colors.green.withValues(alpha: 0.1)
                                  : Colors.grey[100],
                              borderRadius: BorderRadius.circular(8),
                              border: Border.all(
                                color: provider.isBusLive
                                    ? Colors.green
                                    : Colors.grey[300]!,
                              ),
                            ),
                            child: Column(
                              children: [
                                Row(
                                  mainAxisAlignment:
                                      MainAxisAlignment.spaceBetween,
                                  children: [
                                    _buildLiveInfo(
                                      'Status',
                                      routeUsesStudentGps
                                          ? provider.hasRoadDistance
                                              ? 'Student GPS route'
                                              : 'Student GPS; route unavailable'
                                          : busLocation == null
                                              ? provider.busStatus
                                              : provider.isBusLive
                                                  ? provider.busStatus
                                                  : 'Live bus location',
                                      color: busLocation != null ||
                                              (routeUsesStudentGps &&
                                                  provider.hasRoadDistance)
                                          ? Colors.green
                                          : Colors.grey,
                                    ),
                                    _buildLiveInfo(
                                      'Distance',
                                      !provider.hasRoadDistance
                                          ? '--'
                                          : '${provider.busDistanceKm.toStringAsFixed(1)} km',
                                    ),
                                    _buildLiveInfo(
                                      'GPS',
                                      busGpsStatus,
                                      color: busGpsStatus == 'Live' ||
                                              busGpsStatus == 'Student live'
                                          ? Colors.green
                                          : Colors.grey,
                                    ),
                                    _buildLiveInfo(
                                      routeUsesStudentGps
                                          ? 'Shared speed'
                                          : 'Speed',
                                      routeUsesStudentGps
                                          ? studentSharedSpeed == null
                                              ? '--'
                                              : '${studentSharedSpeed.toStringAsFixed(0)} km/h'
                                          : busLocation == null
                                              ? '--'
                                              : '${busLocation.speed.toStringAsFixed(0)} km/h',
                                    ),
                                    _buildLiveInfo(
                                      routeUsesStudentGps ? 'ETA*' : 'ETA',
                                      !provider.hasEtaEstimate
                                          ? '--'
                                          : provider.busEtaMinutes <= 0
                                              ? provider.hasRoadDistance &&
                                                      provider.busDistanceKm <=
                                                          0.05
                                                  ? 'Arriving'
                                                  : 'Unavailable'
                                              : '${provider.busEtaMinutes} min',
                                    ),
                                  ],
                                ),
                                if (studentLocation != null)
                                  Padding(
                                    padding: const EdgeInsets.only(top: 8),
                                    child: Row(
                                      children: [
                                        const Icon(
                                          Icons.person_pin_circle_rounded,
                                          color: Colors.deepPurple,
                                          size: 18,
                                        ),
                                        const SizedBox(width: 6),
                                        Expanded(
                                          child: Text(
                                            routeUsesStudentGps
                                                ? provider.hasRoadDistance
                                                    ? 'Road route uses a shared student GPS because driver GPS is unavailable.'
                                                    : 'Student GPS is available, but OSRM could not calculate the road route.'
                                                : 'Student-shared GPS is displayed separately from the driver route.',
                                            style: TextStyle(
                                              fontSize: 11,
                                              color: Colors.grey[700],
                                            ),
                                          ),
                                        ),
                                      ],
                                    ),
                                  ),
                                if (busLocation == null) ...[
                                  const SizedBox(height: 8),
                                  Text(
                                    provider.predictionNotice ??
                                        'Waiting for a live bus location...',
                                    style: TextStyle(
                                      fontSize: 12,
                                      color: Colors.grey,
                                      fontStyle: FontStyle.italic,
                                    ),
                                  ),
                                ],
                              ],
                            ),
                          ),
                          if (prediction != null) ...[
                            const SizedBox(height: 8),
                            Text(
                              'Route: ${prediction.routeName} • Bus ${prediction.busNumber}',
                              style: TextStyle(
                                fontSize: 12,
                                color: Colors.grey[600],
                              ),
                            ),
                          ],
                          if (boardingConfirmation != null) ...[
                            const SizedBox(height: 12),
                            Container(
                              width: double.infinity,
                              padding: const EdgeInsets.all(12),
                              decoration: BoxDecoration(
                                color: boardingConfirmation.status == 'pending'
                                    ? Colors.orange.withValues(alpha: 0.12)
                                    : Colors.green.withValues(alpha: 0.1),
                                borderRadius: BorderRadius.circular(10),
                                border: Border.all(
                                  color:
                                      boardingConfirmation.status == 'pending'
                                          ? Colors.orange
                                          : Colors.green,
                                ),
                              ),
                              child: Column(
                                crossAxisAlignment: CrossAxisAlignment.start,
                                children: [
                                  Text(
                                    boardingConfirmation.status == 'pending'
                                        ? 'Bus ${boardingConfirmation.busNumber} is within 2 km'
                                        : boardingConfirmation.status ==
                                                'boarded'
                                            ? 'Boarded confirmed for today'
                                            : 'Missed confirmed for today',
                                    style: const TextStyle(
                                      fontWeight: FontWeight.w600,
                                    ),
                                  ),
                                  if (boardingConfirmation.status ==
                                      'pending') ...[
                                    const SizedBox(height: 4),
                                    const Text('Did you board this bus today?'),
                                    const SizedBox(height: 8),
                                    Row(
                                      children: [
                                        Expanded(
                                          child: OutlinedButton(
                                            onPressed:
                                                _confirmingBoardingBusId == null
                                                    ? () => _confirmBoarding(
                                                          provider,
                                                          boardingConfirmation,
                                                          'missed',
                                                        )
                                                    : null,
                                            child: const Text('Missed'),
                                          ),
                                        ),
                                        const SizedBox(width: 8),
                                        Expanded(
                                          child: ElevatedButton(
                                            onPressed:
                                                _confirmingBoardingBusId == null
                                                    ? () => _confirmBoarding(
                                                          provider,
                                                          boardingConfirmation,
                                                          'boarded',
                                                        )
                                                    : null,
                                            child: const Text('Boarded'),
                                          ),
                                        ),
                                      ],
                                    ),
                                  ],
                                ],
                              ),
                            ),
                          ],

                          const SizedBox(height: 20),

                          // Action Buttons
                          Row(
                            children: [
                              Expanded(
                                child: ElevatedButton(
                                  onPressed: _changeStop,
                                  style: ElevatedButton.styleFrom(
                                    backgroundColor: Colors.grey[200],
                                    foregroundColor: Colors.black,
                                    padding: const EdgeInsets.symmetric(
                                        vertical: 14),
                                  ),
                                  child: const Text(
                                    'Change Stop',
                                    style: TextStyle(
                                      fontSize: 16,
                                      fontWeight: FontWeight.w600,
                                    ),
                                  ),
                                ),
                              ),
                              const SizedBox(width: 12),
                              Expanded(
                                child: ElevatedButton(
                                  onPressed: _confirmSelection,
                                  style: ElevatedButton.styleFrom(
                                    backgroundColor: Colors.blue,
                                    padding: const EdgeInsets.symmetric(
                                        vertical: 14),
                                  ),
                                  child: const Text(
                                    'Set Boarding Stop',
                                    style: TextStyle(
                                      fontSize: 16,
                                      fontWeight: FontWeight.w600,
                                      color: Colors.white,
                                    ),
                                  ),
                                ),
                              ),
                            ],
                          ),
                          const SizedBox(height: 12),
                          // Stop Tracking Button - clears tracking state and stops updates
                          SizedBox(
                            width: double.infinity,
                            child: OutlinedButton.icon(
                              onPressed: () async {
                                await context
                                    .read<StopPredictionProvider>()
                                    .stopTracking();
                                if (context.mounted) Navigator.pop(context);
                              },
                              icon: const Icon(Icons.stop_circle,
                                  color: Colors.red),
                              label: const Text(
                                'Stop Tracking',
                                style: TextStyle(
                                  color: Colors.red,
                                  fontSize: 16,
                                  fontWeight: FontWeight.w600,
                                ),
                              ),
                              style: OutlinedButton.styleFrom(
                                side: const BorderSide(color: Colors.red),
                                padding:
                                    const EdgeInsets.symmetric(vertical: 12),
                              ),
                            ),
                          ),
                        ],
                      ),
                    ),
                  ),
                ),

              // Instruction when no stop selected
              if (activeStop == null && !_isSearchFocused)
                Positioned(
                  bottom: 20,
                  left: 20,
                  right: 20,
                  child: Container(
                    padding: const EdgeInsets.all(16),
                    decoration: BoxDecoration(
                      color: Colors.white,
                      borderRadius: BorderRadius.circular(12),
                      boxShadow: [
                        BoxShadow(
                          color: Colors.black.withValues(alpha: 0.1),
                          blurRadius: 8,
                        ),
                      ],
                    ),
                    child: Column(
                      mainAxisSize: MainAxisSize.min,
                      children: [
                        const Icon(
                          Icons.search,
                          size: 40,
                          color: Colors.blue,
                        ),
                        const SizedBox(height: 12),
                        const Text(
                          'Search for your boarding stop',
                          textAlign: TextAlign.center,
                          style: TextStyle(
                            fontSize: 16,
                            fontWeight: FontWeight.w600,
                          ),
                        ),
                        const SizedBox(height: 8),
                        Text(
                          'Use the search bar to find and select a nearby stop',
                          textAlign: TextAlign.center,
                          style: TextStyle(
                            fontSize: 12,
                            color: Colors.grey[600],
                          ),
                        ),
                      ],
                    ),
                  ),
                ),
            ],
          ),
        );
      },
    );
  }
}
