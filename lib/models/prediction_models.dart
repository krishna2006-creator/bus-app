import 'package:latlong2/latlong.dart';

class BusStop {
  final int id;
  final String name;
  final LatLng location;

  BusStop({required this.id, required this.name, required this.location});

  factory BusStop.fromJson(Map<String, dynamic> json) {
    return BusStop(
      id: json['id'],
      name: json['name'] ?? json['stop_name'] ?? 'Unknown Stop',
      location: LatLng(json['latitude'], json['longitude']),
    );
  }
}

class PredictionResponse {
  final int busId;
  final String busNumber;
  final String routeName;
  final int etaMinutes;
  final double distanceKm;
  final String trafficLevel;
  final bool isToCollege;
  final DateTime arrivalTime;
  final String phase;
  final String locationSource;
  final double? originLatitude;
  final double? originLongitude;
  final double? speedKmh;
  final DateTime? originTimestamp;
  final bool hasRoadDistance;
  final bool hasTravelDuration;
  final String? backendStatus;
  final List<LatLng> routePoints;

  /// Human-readable status derived from distance/ETA
  String get status {
    if (backendStatus != null && backendStatus!.isNotEmpty) {
      return backendStatus!;
    }
    if (!hasRoadDistance) return 'Route unavailable';
    if (distanceKm < 0.25) return 'Bus Arriving';
    if (distanceKm < 1.0) return 'Bus Very Close';
    if (distanceKm < 3.0) return 'Bus Approaching';
    return 'Bus On The Way';
  }

  PredictionResponse({
    required this.busId,
    required this.busNumber,
    required this.routeName,
    required this.etaMinutes,
    required this.distanceKm,
    required this.trafficLevel,
    required this.isToCollege,
    required this.arrivalTime,
    this.phase = 'boarding',
    this.locationSource = 'driver',
    this.originLatitude,
    this.originLongitude,
    this.speedKmh,
    this.originTimestamp,
    this.hasRoadDistance = true,
    this.hasTravelDuration = true,
    this.backendStatus,
    this.routePoints = const [],
  });

  factory PredictionResponse.fromJson(Map<String, dynamic> json) {
    final rawArrival = json['arrival_time'] ?? json['timestamp'];
    final target = (json['target'] ?? '').toString().toLowerCase();
    final rawDistance = json['distance_km'];
    final rawEta = json['eta_minutes'] ?? json['duration_mins'];
    final routePoints = (json['route_points'] as List<dynamic>? ?? [])
        .whereType<List<dynamic>>()
        .where(
            (point) => point.length >= 2 && point[0] is num && point[1] is num)
        .map((point) {
          final longitude = (point[0] as num).toDouble();
          final latitude = (point[1] as num).toDouble();
          return LatLng(latitude, longitude);
        })
        .where((point) =>
            point.latitude.isFinite &&
            point.longitude.isFinite &&
            point.latitude >= -90 &&
            point.latitude <= 90 &&
            point.longitude >= -180 &&
            point.longitude <= 180)
        .toList(growable: false);
    final parsedDistance =
        rawDistance is num && rawDistance.isFinite && rawDistance >= 0;
    final parsedEta = rawEta is num &&
        rawEta.isFinite &&
        rawEta >= 0 &&
        (rawEta > 0 || (rawDistance is num && rawDistance <= 0));
    final isToCollege =
        json['is_to_college'] == true || target.contains('college');
    return PredictionResponse(
      busId: (json['bus_id'] as num).toInt(),
      busNumber: (json['bus_number'] ?? json['bus_id']).toString(),
      routeName: json['route_name'] ?? 'Unknown Route',
      etaMinutes: rawEta is num ? rawEta.round() : 0,
      distanceKm: rawDistance is num ? rawDistance.toDouble() : 0,
      trafficLevel: (json['traffic_level'] ?? 'normal').toString(),
      isToCollege: isToCollege,
      arrivalTime: rawArrival != null
          ? DateTime.tryParse(rawArrival.toString()) ?? DateTime.now()
          : DateTime.now(),
      routePoints: routePoints,
      phase:
          (json['phase'] ?? (isToCollege ? 'college' : 'boarding')).toString(),
      locationSource:
          (json['location_source'] ?? 'driver').toString().toLowerCase(),
      originLatitude: json['origin_latitude'] is num &&
              (json['origin_latitude'] as num).isFinite
          ? (json['origin_latitude'] as num).toDouble()
          : null,
      originLongitude: json['origin_longitude'] is num &&
              (json['origin_longitude'] as num).isFinite
          ? (json['origin_longitude'] as num).toDouble()
          : null,
      speedKmh: json['speed_kmh'] is num && (json['speed_kmh'] as num).isFinite
          ? (json['speed_kmh'] as num).toDouble()
          : null,
      originTimestamp: DateTime.tryParse(
        json['location_timestamp']?.toString() ?? '',
      ),
      hasRoadDistance: parsedDistance,
      hasTravelDuration: parsedEta,
      backendStatus: json['status']?.toString(),
    );
  }
}

class BoardingConfirmation {
  final int busId;
  final String busNumber;
  final String status;
  final String serviceDate;

  const BoardingConfirmation({
    required this.busId,
    required this.busNumber,
    required this.status,
    required this.serviceDate,
  });

  factory BoardingConfirmation.fromJson(Map<String, dynamic> json) {
    return BoardingConfirmation(
      busId: (json['bus_id'] as num).toInt(),
      busNumber: (json['bus_number'] ?? json['bus_id']).toString(),
      status: (json['status'] ?? 'pending').toString(),
      serviceDate: (json['service_date'] ?? '').toString(),
    );
  }
}
