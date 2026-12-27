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
  final List<LatLng> routePoints;

  /// Human-readable status derived from distance/ETA
  String get status {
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
    this.routePoints = const [],
  });

  factory PredictionResponse.fromJson(Map<String, dynamic> json) {
    final rawArrival = json['arrival_time'] ?? json['timestamp'];
    final target = (json['target'] ?? '').toString().toLowerCase();
    final routePoints = (json['route_points'] as List<dynamic>? ?? [])
        .whereType<List<dynamic>>()
        .where(
            (point) => point.length >= 2 && point[0] is num && point[1] is num)
        .map((point) => LatLng(
              (point[0] as num).toDouble(),
              (point[1] as num).toDouble(),
            ))
        .toList(growable: false);
    return PredictionResponse(
      busId: (json['bus_id'] as num).toInt(),
      busNumber: (json['bus_number'] ?? json['bus_id']).toString(),
      routeName: json['route_name'] ?? 'Unknown Route',
      etaMinutes:
          ((json['eta_minutes'] ?? json['duration_mins'] ?? 0) as num).round(),
      distanceKm: ((json['distance_km'] ?? 0) as num).toDouble(),
      trafficLevel: (json['traffic_level'] ?? 'normal').toString(),
      isToCollege: json['is_to_college'] == true || target.contains('college'),
      arrivalTime: rawArrival != null
          ? DateTime.parse(rawArrival.toString())
          : DateTime.now(),
      routePoints: routePoints,
      phase: (json['phase'] ??
              (json['is_to_college'] == true || target.contains('college')
                  ? 'college'
                  : 'boarding'))
          .toString(),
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
