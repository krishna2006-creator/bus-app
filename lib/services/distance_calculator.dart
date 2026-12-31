import 'package:http/http.dart' as http;
import 'dart:convert';
import 'package:flutter/foundation.dart';
import 'package:latlong2/latlong.dart' as latlong;
import 'dart:math' as math;
import 'package:agni_college_bus_tracker/config/app_config.dart';

class RoadRoute {
  final double distanceKm;
  final int durationMinutes;
  final List<latlong.LatLng> points;

  const RoadRoute({
    required this.distanceKm,
    required this.durationMinutes,
    required this.points,
  });
}

/// Driving routes from the configured OSRM-compatible service.
class DistanceCalculator {
  static const Duration _cacheLifetime = Duration(seconds: 25);
  static const Duration _requestTimeout = Duration(seconds: 12);
  static final Map<String, _CachedRoute> _routeCache = {};
  static final Map<String, Future<RoadRoute?>> _pendingRoutes = {};

  /// Returns null if the routing service cannot provide a valid drivable route.
  static Future<RoadRoute?> getRoadRoute(
    double startLat,
    double startLng,
    double endLat,
    double endLng,
  ) async {
    if (!_isValidCoordinate(startLat, startLng) ||
        !_isValidCoordinate(endLat, endLng)) {
      return null;
    }

    final key = _routeKey(startLat, startLng, endLat, endLng);
    final cached = _routeCache[key];
    if (cached != null &&
        DateTime.now().difference(cached.createdAt) <= _cacheLifetime) {
      return cached.route;
    }
    final pending = _pendingRoutes[key];
    if (pending != null) return pending;

    final request = _fetchRoadRoute(startLat, startLng, endLat, endLng);
    _pendingRoutes[key] = request;
    try {
      final route = await request;
      if (route != null) {
        if (_routeCache.length >= 256) _routeCache.clear();
        _routeCache[key] = _CachedRoute(route, DateTime.now());
      }
      return route;
    } finally {
      _pendingRoutes.remove(key);
    }
  }

  static Future<RoadRoute?> _fetchRoadRoute(
    double startLat,
    double startLng,
    double endLat,
    double endLng,
  ) async {
    final coordinates = '$startLng,$startLat;$endLng,$endLat';
    final uri = Uri.parse(
      '${AppConfig.routingBaseUrl}/route/v1/driving/$coordinates',
    ).replace(queryParameters: {
      'overview': 'full',
      'geometries': 'geojson',
      'steps': 'false',
    });

    try {
      final response = await http.get(uri).timeout(_requestTimeout);
      if (response.statusCode != 200) {
        debugPrint('OSRM route request failed: ${response.statusCode}');
        return null;
      }
      final decoded = jsonDecode(response.body);
      if (decoded is! Map<String, dynamic>) return null;
      return parseOsrmRouteResponse(decoded);
    } catch (error) {
      debugPrint('OSRM route request failed: $error');
      return null;
    }
  }

  @visibleForTesting
  static RoadRoute? parseOsrmRouteResponse(Map<String, dynamic> data) {
    if (data['code'] != 'Ok' || data['routes'] is! List) return null;
    final routes = data['routes'] as List;
    if (routes.isEmpty || routes.first is! Map<String, dynamic>) return null;

    final route = routes.first as Map<String, dynamic>;
    final distanceMeters = route['distance'];
    final durationSeconds = route['duration'];
    final geometry = route['geometry'];
    final coordinates =
        geometry is Map<String, dynamic> ? geometry['coordinates'] : null;
    if (distanceMeters is! num ||
        !distanceMeters.isFinite ||
        distanceMeters < 0 ||
        durationSeconds is! num ||
        !durationSeconds.isFinite ||
        durationSeconds < 0 ||
        coordinates is! List) {
      return null;
    }

    final points = <latlong.LatLng>[];
    for (final coordinate in coordinates) {
      if (coordinate is! List ||
          coordinate.length < 2 ||
          coordinate[0] is! num ||
          coordinate[1] is! num) {
        return null;
      }
      final longitude = (coordinate[0] as num).toDouble();
      final latitude = (coordinate[1] as num).toDouble();
      if (!_isValidCoordinate(latitude, longitude)) return null;
      points.add(latlong.LatLng(latitude, longitude));
    }
    if (points.length < 2) return null;

    return RoadRoute(
      distanceKm: distanceMeters.toDouble() / 1000,
      durationMinutes: (durationSeconds / 60).ceil(),
      points: List.unmodifiable(points),
    );
  }

  static bool _isValidCoordinate(double latitude, double longitude) =>
      latitude.isFinite &&
      longitude.isFinite &&
      latitude >= -90 &&
      latitude <= 90 &&
      longitude >= -180 &&
      longitude <= 180;

  static String _routeKey(
    double startLat,
    double startLng,
    double endLat,
    double endLng,
  ) =>
      '${startLat.toStringAsFixed(4)},${startLng.toStringAsFixed(4)}:'
      '${endLat.toStringAsFixed(6)},${endLng.toStringAsFixed(6)}';

  /// Returns road distance when available; retains the legacy Haversine
  /// fallback for callers that only need a rough distance estimate.
  static Future<double> getDistance(
    double startLat,
    double startLng,
    double endLat,
    double endLng,
  ) async {
    final route = await getRoadRoute(startLat, startLng, endLat, endLng);
    return route?.distanceKm ??
        _haversineDistance(startLat, startLng, endLat, endLng);
  }

  /// Get estimated travel duration in minutes
  static Future<int> getDuration(
    double startLat,
    double startLng,
    double endLat,
    double endLng,
  ) async {
    final route = await getRoadRoute(startLat, startLng, endLat, endLng);
    return route?.durationMinutes ?? 0;
  }

  /// Get route polyline for visualization
  static Future<List<latlong.LatLng>> getRoutePolyline(
    double startLat,
    double startLng,
    double endLat,
    double endLng,
  ) async {
    final route = await getRoadRoute(startLat, startLng, endLat, endLng);
    return route?.points ?? const [];
  }

  /// Calculate route through multiple waypoints (for boarding points)
  static Future<Map<String, dynamic>> getMultiPointDistance(
    double startLat,
    double startLng,
    List<Map<String, double>> waypoints, // [{lat, lng}, ...]
    double endLat,
    double endLng,
  ) async {
    try {
      final points = [
        {'lat': startLat, 'lng': startLng},
        ...waypoints,
        {'lat': endLat, 'lng': endLng},
      ];
      if (points.any((point) =>
          point['lat'] == null ||
          point['lng'] == null ||
          !_isValidCoordinate(point['lat']!, point['lng']!))) {
        throw ArgumentError('Invalid route waypoint');
      }
      final coordinates =
          points.map((point) => '${point['lng']},${point['lat']}').join(';');
      final uri = Uri.parse(
        '${AppConfig.routingBaseUrl}/route/v1/driving/$coordinates',
      ).replace(queryParameters: {
        'overview': 'false',
        'geometries': 'geojson',
        'steps': 'false',
      });
      final response = await http.get(uri).timeout(_requestTimeout);
      if (response.statusCode != 200) {
        throw http.ClientException(
            'OSRM multi-point route failed: ${response.statusCode}', uri);
      }
      final decoded = jsonDecode(response.body);
      if (decoded is! Map<String, dynamic> ||
          decoded['code'] != 'Ok' ||
          decoded['routes'] is! List ||
          (decoded['routes'] as List).isEmpty) {
        throw const FormatException('OSRM returned no multi-point route');
      }
      final route = (decoded['routes'] as List).first as Map<String, dynamic>;
      final legs = route['legs'] as List<dynamic>? ?? const [];
      final distances = legs
          .map((leg) => ((leg['distance'] as num).toDouble() / 1000))
          .toList();
      final durations = legs
          .map((leg) => ((leg['duration'] as num).toDouble() / 60).ceil())
          .toList();
      return {
        'distance_km': (route['distance'] as num).toDouble() / 1000,
        'duration_minutes': ((route['duration'] as num).toDouble() / 60).ceil(),
        'waypoint_distances': distances,
        'waypoint_durations': durations,
      };
    } catch (error) {
      debugPrint('Error calculating multi-point road route: $error');
      rethrow;
    }
  }

  /// Simple Haversine distance calculation (fallback, in km)
  static double _haversineDistance(
    double lat1,
    double lon1,
    double lat2,
    double lon2,
  ) {
    const R = 6371; // Earth radius in kilometers
    final dLat = _toRad(lat2 - lat1);
    final dLon = _toRad(lon2 - lon1);

    final a = math.sin(dLat / 2) * math.sin(dLat / 2) +
        math.cos(_toRad(lat1)) *
            math.cos(_toRad(lat2)) *
            math.sin(dLon / 2) *
            math.sin(dLon / 2);

    final c = 2 * math.atan2(math.sqrt(a), math.sqrt(1 - a));

    return R * c;
  }

  static double _toRad(double value) => value * math.pi / 180;

  static void clearCache() {
    _routeCache.clear();
  }

  static Map<String, int> getCacheStats() {
    return {'route_entries': _routeCache.length};
  }
}

class _CachedRoute {
  final RoadRoute route;
  final DateTime createdAt;

  const _CachedRoute(this.route, this.createdAt);
}
